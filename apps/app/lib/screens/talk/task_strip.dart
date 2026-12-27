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
import '../../ui/avatar.dart';
import '../../ui/glass.dart';
import '../../ui/icon.dart';
import '../../ui/press.dart';
import '../../ui/said.dart';
import '../../words/tasks_pt_br.dart';
import '../../words/words.dart';
import '../tasks/cancel_task.dart';
import '../tasks/state_box.dart';
import '../tasks/task_facts.dart';
import '../tasks/task_ring.dart';
import '../tasks/task_steps.dart';
import 'boxes.dart';
import 'strip_rows.dart';

/// Over the field, for as long as something goes on in the conversation. One task: the step that the bot is at, and it
/// opens on all of them, and on the way to the task and out of it. More: a line for all, which opens on a row for each.
/// With nothing it takes no room.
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
    (state) => stripOf(state, widget.channelId),
    builder: (context, view, _) => view == null
        ? const SizedBox.shrink()
        : Padding(
            padding: EdgeInsets.only(bottom: widget.gap),
            child: Focus(canRequestFocus: false, skipTraversal: true, onKeyEvent: _key, child: _strip(context, view)),
          ),
  );

  static const _radius = BorderRadius.all(Radius.circular(24));

  Widget _strip(BuildContext context, StripView view) {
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
              child: _Low(
                child: switch (view) {
                  OneTask() => _inside(context, view),
                  ManyRows(:final head, :final rows) => _Scrolls(
                    _scroll,
                    label: head,
                    child: Padding(
                      padding: const EdgeInsets.symmetric(vertical: 4),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [for (final row in rows) _Row(row, key: ValueKey(row.id))],
                      ),
                    ),
                  ),
                },
              ),
            ),
        ],
      ),
    );
  }

  Widget _inside(BuildContext context, OneTask view) => _Scrolls(
    _scroll,
    label: view.task.title,
    child: TaskCancel(
      view.task,
      key: ValueKey(view.task.taskId),
      name: isolate(view.bot?.name ?? taskWords.one),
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
  );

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
  final StripView view;
  final bool isOpen;
  final FocusNode focusNode;
  final VoidCallback onPress;

  static (Widget, String, String) _one(BuildContext context, Task task, Bot? bot, {required bool isNamed}) {
    final name = isolate(bot?.name ?? t.conversation.unknownBot);
    final short = shortOf(task, name);
    final now = stepNow(task);
    final atStep = TaskLook.of(task) == TaskLook.running && now != null;
    return (
      TaskRing(done: stepsDone(task), of: task.steps.length, color: inkOf(context, bot)),
      atStep ? task.steps[now].text : short,
      [if (isNamed) name, if (atStep) short, isolate(task.title)].join(' · '),
    );
  }

  @override
  Widget build(BuildContext context) {
    final (Widget mark, String head, String under) = switch (view) {
      OneTask(:final task, :final bot, :final isNamed) => _one(context, task, bot, isNamed: isNamed),
      ManyRows(:final head, :final under, :final rows) => (_Faces([for (final row in rows) ?row.bot]), head, under),
    };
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
              mark,
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Said(
                      head,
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

/// Faces at most.
const _most = 3;

/// Those of the bots, each a little over the one before it.
class _Faces extends StatelessWidget {
  const _Faces(this.bots);
  final List<Bot> bots;

  static const _size = 25.0;
  static const _step = 19.0;

  @override
  Widget build(BuildContext context) {
    final shown = bots.take(_most).toList();
    return ExcludeSemantics(
      child: SizedBox(
        width: shown.isEmpty ? 0 : _size + _step * (shown.length - 1),
        height: _size,
        child: Stack(
          children: [
            for (final (i, bot) in shown.indexed)
              Positioned(
                left: _step * i,
                child: Avatar.still(bot, size: _size),
              ),
          ],
        ),
      ),
    );
  }
}

/// What one bot goes on with, and the way to it.
class _Row extends StatelessWidget {
  const _Row(this.row, {super.key});
  final StripRow row;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    return Press(
      onPress: () => RouterScope.of(context).go(row.leadsTo, beside: context.shellWidth.beside),
      hoverColor: color.wash,
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: 54),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 5),
          child: Row(
            spacing: 12,
            children: [
              if (row.bot case final bot?) Avatar.still(bot, size: 30),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Said(
                      row.says,
                      lines: 1,
                      style: TextStyles.choice.copyWith(color: color.text, fontWeight: FontWeight.w600),
                    ),
                    Text.rich(
                      TextSpan(
                        text: '${row.name} · ',
                        children: [
                          TextSpan(
                            text: row.short,
                            style: row.waits ? TextStyle(color: color.brand) : null,
                          ),
                        ],
                      ),
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyles.hint.copyWith(color: context.talk.support, height: 1.35),
                    ),
                  ],
                ),
              ),
              if (row.of > 0) TaskRing(done: row.done, of: row.of, color: inkOf(context, row.bot), size: 24),
            ],
          ),
        ),
      ),
    );
  }
}

/// It leaves room for the conversation.
class _Low extends StatelessWidget {
  const _Low({required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final window = MediaQuery.sizeOf(context).height - MediaQuery.viewInsetsOf(context).bottom;
    return ConstrainedBox(
      constraints: BoxConstraints(maxHeight: max(120, window * 0.42)),
      child: child,
    );
  }
}

/// It scrolls when it needs more.
class _Scrolls extends StatelessWidget {
  const _Scrolls(this.scroll, {required this.label, required this.child});
  final ScrollController scroll;
  final String label;
  final Widget child;

  @override
  Widget build(BuildContext context) => KeyScroll(
    scroll: scroll,
    label: label,
    child: SingleChildScrollView(controller: scroll, primary: false, child: child),
  );
}

/// Where a task ended in the conversation, and the way to it. When it failed and the bot did not say why, that is said
/// here, with the way to ask.
class TaskEnd extends StatelessWidget {
  const TaskEnd(this.task, {required this.onAskWhy, super.key});
  final Task task;

  /// Writes a text in the field.
  final ValueChanged<String> onAskWhy;

  @override
  Widget build(BuildContext context) => Select(
    (state) => !isSilent(state, task)
        ? null
        : (
            name: isolate(writerIn(state, task.botId)?.name ?? t.conversation.unknownBot),
            asks: canAskWhy(state, task) ? asksWhyWith(state, task) : null,
          ),
    builder: (context, silent, _) => silent == null
        ? _EndLine(task)
        : Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              _EndLine(task),
              const SizedBox(height: 12),
              SelectionContainer.disabled(child: _silent(context, silent.name, silent.asks)),
            ],
          ),
  );

  Widget _silent(BuildContext context, String name, String? asks) {
    final now = stepNow(task);
    return StateBox(
      pic: Pic.alert,
      ink: context.fold.color.stoppedTalk,
      head: taskWords.silentHead(name),
      says: taskWords.silentSays(
        tries: task.attempt,
        step: now == null ? null : now + 1,
        at: now == null ? null : isolate(task.steps[now].text),
        done: stepsDone(task),
      ),
      act: taskWords.askWhy,
      onAct: asks == null ? null : () => onAskWhy(asks),
    );
  }
}

class _EndLine extends StatelessWidget {
  const _EndLine(this.task);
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
