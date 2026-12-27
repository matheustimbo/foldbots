import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/folded.dart';
import '../../ui/icon.dart';
import '../../ui/page_frame.dart';
import '../../ui/peek.dart';
import '../../ui/press.dart';
import '../../ui/rows.dart';
import '../../ui/said.dart';
import '../../words/sentences.dart';
import '../../words/tasks_pt_br.dart';
import '../../words/time.dart';
import '../../words/words.dart';
import '../talk/message_row.dart' show OwnBalloon;
import 'cancel_task.dart';
import 'task_facts.dart';
import 'task_ring.dart';
import 'task_steps.dart';

typedef _View = ({Task? task, Bot? bot, String? request, Reason? refusal, String? question, bool isRead, bool hasTalk});

/// One task: how it is and what it needs, what the owner asked for, and the steps in the bot's words.
class TaskScreen extends StatefulWidget {
  const TaskScreen(this.route, {super.key});
  final TaskRoute route;

  @override
  State<TaskScreen> createState() => _TaskScreenState();
}

class _TaskScreenState extends State<TaskScreen> {
  late final _router = RouterScope.of(context);
  late final _client = ClientScope.of(context).client;
  Cancel? _release;

  /// From where it was opened, which does not change while the page goes away.
  late final _above = _router.above;

  TaskId get _id => widget.route.taskId;

  @override
  void initState() {
    super.initState();
    onceHere(() => _release = _client.showTask(_id));
  }

  @override
  void dispose() {
    _release?.call();
    super.dispose();
  }

  _View _pick(ClientState state) {
    final task = state.tasks[_id];
    return (
      task: task,
      bot: task == null ? null : writerIn(state, task.botId),
      request: state.tasks.requests[_id],
      refusal: state.tasks.refusals[_id],
      question: task != null && TaskLook.of(task) == TaskLook.asks ? questionFor(state, task) : null,
      isRead: state.status == ConnectionStatus.live,
      hasTalk: task != null && talkIn(state, task.channelId) != null,
    );
  }

  void _toTalk(ChannelId channelId) {
    final beside = context.shellWidth.beside;
    // On a phone the conversation it was opened from is the page before this one.
    if (!beside && _router.above == TalkRoute(channelId)) return _router.up();
    _router.go(TalkRoute(channelId), beside: beside);
  }

  @override
  Widget build(BuildContext context) => PageFrame(
    title: taskWords.one,
    back: _above is TalkRoute ? taskWords.backToTalk : taskWords.back,
    onBack: context.shellWidth.beside ? null : _router.up,
    child: Select(_pick, builder: (context, view, _) => _content(context, view)),
  );

  Widget _content(BuildContext context, _View view) {
    final task = view.task;
    if (task == null) return _missing(context, view);
    final bot = view.bot;
    final name = isolate(bot?.name ?? t.conversation.unknownBot);
    final done = stepsDone(task);
    final look = TaskLook.of(task);
    final openTalk = view.hasTalk ? () => _toTalk(task.channelId) : null;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _Headline(task, bot: bot, name: name),
        _StateBox(
          task,
          name: name,
          question: view.question,
          onTalk: openTalk,
          onResume: () => _client.setPaused(task.botId, paused: false),
        ),
        if (view.request case final request?) ...[
          _Cap(taskWords.yourRequest),
          OwnBalloon(request),
        ] else if (view.refusal case final refusal?)
          Padding(
            padding: const EdgeInsets.only(top: 12),
            child: Text(
              taskWords.notRead(whyNot(refusal)),
              style: TextStyles.hint.copyWith(color: context.fold.color.stoppedTalk),
            ),
          ),
        if (task.steps.isNotEmpty) ...[
          _Cap(taskWords.countedBy(name), end: taskWords.doneOf(done, task.steps.length)),
          WashBox(
            child: Padding(
              padding: const EdgeInsets.fromLTRB(15, 15, 15, 7),
              child: TaskSteps(task, color: inkOf(context, bot)),
            ),
          ),
        ],
        if (look == TaskLook.running && openTalk != null)
          Padding(
            padding: const EdgeInsets.only(top: 17),
            child: SheetRows(
              under: 0,
              children: [PlateRow(icon: Pic.bot, name: taskWords.openTalk, onPress: openTalk)],
            ),
          ),
        if (look.isOpen)
          Padding(
            padding: const EdgeInsets.only(top: 17),
            child: TaskCancel(
              task,
              key: ValueKey(task.taskId),
              name: name,
              builder: (context, act, {required asks}) => asks
                  ? WashBox(
                      child: Padding(padding: const EdgeInsets.all(15), child: act),
                    )
                  : Center(heightFactor: 1, child: IntrinsicWidth(child: act)),
            ),
          ),
      ],
    );
  }

  Widget _missing(BuildContext context, _View view) {
    final refusal = view.refusal;
    final isGone = refusal == const Rejected(CommandRejectionKnown.taskNotFound);
    final color = context.fold.color;
    final hint = TextStyles.body.copyWith(color: context.talk.support);
    if (refusal == null) {
      return Semantics(
        container: true,
        liveRegion: true,
        child: Text(taskWords.loading, textAlign: TextAlign.center, style: hint),
      );
    }
    return Column(
      children: [
        const SizedBox(height: 44),
        Semantics(
          container: true,
          liveRegion: true,
          child: Text(
            isGone ? taskWords.gone : taskWords.notRead(whyNot(refusal)),
            textAlign: TextAlign.center,
            style: TextStyles.answered.copyWith(color: color.text),
          ),
        ),
        const SizedBox(height: 6),
        if (isGone)
          Text(taskWords.goneHint, textAlign: TextAlign.center, style: hint)
        else
          _Act(t.conversation.retry, onPress: _client.readTasksAgain),
      ],
    );
  }
}

class _Headline extends StatelessWidget {
  const _Headline(this.task, {required this.bot, required this.name});
  final Task task;
  final Bot? bot;
  final String name;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(2, 4, 2, 14),
    child: Row(
      spacing: 13,
      children: [
        if (bot case final bot?) Avatar(bot, size: 44),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Semantics(
                header: true,
                child: Said(
                  task.title,
                  style: TextStyles.space.copyWith(color: context.fold.color.text, fontSize: 19, height: 1.25),
                ),
              ),
              const SizedBox(height: 2),
              Now(
                (context, now) => Text(
                  [
                    name,
                    if (bot?.job case final job?) isolate(job),
                    isTaskOpen(task) ? t.time.since(shortTime(task.createdAt, now)) : noticedAt(task.since, now),
                  ].join(' · '),
                  style: TextStyles.hint.copyWith(color: context.talk.support),
                ),
              ),
            ],
          ),
        ),
      ],
    ),
  );
}

class _Cap extends StatelessWidget {
  const _Cap(this.says, {this.end});
  final String says;
  final String? end;

  @override
  Widget build(BuildContext context) {
    final style = TextStyles.group.copyWith(color: context.talk.support);
    return Padding(
      padding: const EdgeInsets.fromLTRB(4, 18, 4, 9),
      // The count goes under the words when there is no room for both.
      child: Wrap(
        alignment: WrapAlignment.spaceBetween,
        spacing: 12,
        children: [
          Semantics(header: true, child: Text(says, style: style)),
          if (end case final end?) Text(end, style: style),
        ],
      ),
    );
  }
}

/// How the task is, and what the owner can do about it. One that goes on says it by its steps.
class _StateBox extends StatelessWidget {
  const _StateBox(
    this.task, {
    required this.name,
    required this.question,
    required this.onTalk,
    required this.onResume,
  });
  final Task task;
  final String name;
  final String? question;

  /// Null: the conversation is gone.
  final VoidCallback? onTalk;
  final VoidCallback onResume;

  @override
  Widget build(BuildContext context) {
    const w = taskWords;
    final done = stepsDone(task);
    final now = stepNow(task);
    final left = task.steps.length - done;
    final look = TaskLook.of(task);
    final color = context.fold.color;
    final (Pic pic, String head, String says, String? act) = switch (look) {
      TaskLook.running => (Pic.talk, '', '', null),
      TaskLook.asks => (Pic.talk, w.asksHead(name), w.asks(question == null ? null : isolate(question!)), w.answer),
      TaskLook.left => (Pic.talk, left == 0 ? w.stoppedHead : w.leftHead(left), w.left(name), w.openTalk),
      TaskLook.limit => (Pic.clock, w.limitHead, w.limit(name), null),
      TaskLook.turn => (Pic.clock, w.waitsTurn, w.turn(name, begun: hasBegun(task)), null),
      TaskLook.again => (Pic.clock, w.triesAgain, w.again(name), null),
      TaskLook.paused => (Pic.pause, w.paused(name), w.pausedSays, w.resume(name)),
      TaskLook.offline => (Pic.computer, w.offline, w.offlineSays, null),
      TaskLook.stopped => (Pic.clock, w.stoppedHead, w.stoppedSays, w.openTalk),
      TaskLook.done => (Pic.check, w.done, w.doneSays, w.seeResult),
      TaskLook.failed => (
        Pic.alert,
        w.failed,
        w.failedSays(name, tries: task.attempt, step: now == null ? null : now + 1, done: done),
        w.seeWhy,
      ),
      TaskLook.cancelled => (Pic.minus, w.cancelled, w.cancelledSays(done), w.openTalk),
      TaskLook.ended => (Pic.tasks, w.endedHead, w.endedSays, w.openTalk),
    };
    if (look == TaskLook.running) return const SizedBox.shrink();
    final onPress = look == TaskLook.paused ? onResume : onTalk;
    final support = context.talk.support;
    final inside = Padding(
      padding: EdgeInsets.fromLTRB(15, 15, 15, act == null || onPress == null ? 15 : 6),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: 13,
        children: [
          PicIcon(
            pic,
            size: 23,
            stroke: 1.75,
            color: switch (look) {
              TaskLook.done => color.finished,
              TaskLook.failed => color.stoppedTalk,
              _ => support,
            },
          ),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Semantics(
                  container: true,
                  liveRegion: true,
                  child: Padding(
                    padding: EdgeInsets.only(right: look.waitsForOwner ? 12 : 0),
                    child: Text(head, style: TextStyles.strong.copyWith(color: color.text)),
                  ),
                ),
                const SizedBox(height: 4),
                Text(
                  says,
                  style: TextStyles.choice.copyWith(color: support, fontWeight: FontWeight.w400, height: 1.5),
                ),
                if ((act, onPress) case (final act?, final onPress?)) _Act(act, onPress: onPress),
              ],
            ),
          ),
        ],
      ),
    );
    return Padding(
      padding: const EdgeInsets.only(bottom: 4),
      child: look.waitsForOwner
          ? Folded(color: color.wash, radius: Sizes.sheetRadius, child: inside)
          : WashBox(child: inside),
    );
  }
}

class _Act extends StatelessWidget {
  const _Act(this.says, {required this.onPress});
  final String says;
  final VoidCallback onPress;

  @override
  Widget build(BuildContext context) => Press(
    onPress: onPress,
    focusOutside: true,
    radius: const BorderRadius.all(Radius.circular(8)),
    child: ConstrainedBox(
      constraints: const BoxConstraints(minHeight: Sizes.touch),
      child: Align(
        alignment: AlignmentDirectional.centerStart,
        widthFactor: 1,
        heightFactor: 1,
        child: Text(
          says,
          style: TextStyles.choice.copyWith(color: context.fold.color.brand, fontWeight: FontWeight.w600),
        ),
      ),
    ),
  );
}
