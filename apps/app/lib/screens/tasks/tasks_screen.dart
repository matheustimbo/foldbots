import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../shell/places.dart';
import '../../shell/spine.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/icon.dart';
import '../../ui/menu.dart';
import '../../ui/menu_row.dart';
import '../../ui/peek.dart';
import '../../ui/round_button.dart';
import '../../ui/rows.dart';
import '../../ui/said.dart';
import '../../words/sentences.dart';
import '../../words/tasks_pt_br.dart';
import '../../words/time.dart';
import '../../words/words.dart';
import 'side_list.dart';
import 'task_facts.dart';
import 'task_ring.dart';

/// The tasks of the bots, where the list stands: those that wait for the owner, those that go on, and those that ended.
/// What a row opens stands over it on a phone, and beside it with more room.
class TasksScreen extends StatefulWidget {
  const TasksScreen({super.key});

  @override
  State<TasksScreen> createState() => _TasksScreenState();
}

typedef _Lists = ({TaskList open, TaskList ended});

BotId? _onlyOf(AppRoute route) => switch (route) {
  TasksRoute(:final of) || TaskRoute(:final of) => of,
  _ => null,
};

class _TasksScreenState extends State<TasksScreen> {
  late final _router = RouterScope.of(context);
  late final _client = ClientScope.of(context).client;
  late AppRoute _here = _router.value;
  final _filter = FocusNode(debugLabel: 'whose tasks the list has');
  final _rows = <TaskId, FocusNode>{};
  Cancel? _open;
  Cancel? _ended;

  BotId? get _only => _onlyOf(_here);

  @override
  void initState() {
    super.initState();
    _router.addListener(_moved);
    onceHere(() {
      _open = _client.showOpenTasks();
      _ended = _client.showEndedTasks(of: _only);
    });
  }

  @override
  void dispose() {
    _router.removeListener(_moved);
    _open?.call();
    _ended?.call();
    _filter.dispose();
    for (final row in _rows.values) {
      row.dispose();
    }
    super.dispose();
  }

  void _moved() {
    final now = _router.value;
    if (!now.isTasks) return;
    final was = _only;
    final from = _router.last;
    setState(() => _here = now);
    if (_only != was && _ended != null) {
      final before = _ended!;
      _ended = _client.showEndedTasks(of: _only);
      before();
    }
    // Back from a task, the focus is on its row.
    if (now is! TasksRoute || from is! TaskRoute) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final focus = FocusManager.instance.primaryFocus;
      if (mounted && (focus == null || focus is FocusScopeNode)) _rows[from.taskId]?.requestFocus();
    });
  }

  _Lists _pick(ClientState state) {
    final open = state.tasks.openList;
    return (open: open, ended: state.tasks.endedList(_only));
  }

  bool _isGoing = false;

  /// Beside the list there is always one open: the first, until the owner opens another.
  void _openFirst(List<Task> all, {required bool isWhole}) {
    if (_isGoing || !isWhole || all.isEmpty || _here is! TasksRoute || !context.shellWidth.beside) return;
    _isGoing = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _isGoing = false;
      if (!mounted || _router.value != _here || !context.shellWidth.beside) return;
      _router.go(TaskRoute(all.first.taskId, of: _only), beside: true);
    });
  }

  void _choose(BotId? of) {
    MenuLayer.of(context).close();
    if (of == _only) return;
    // Beside the list the way is replaced, and on a phone too: another choice is no other page.
    _router.go(TasksRoute(of: of), beside: true);
  }

  void _menu() {
    final state = ClientScope.of(context).state;
    MenuLayer.of(context).open(
      opener: _filter,
      label: taskWords.of,
      rows: (_) => SheetRows.bare(
        children: [
          MenuRow(icon: Pic.tasks, name: taskWords.allBots, onPress: () => _choose(null)),
          for (final bot in state.bots) FilterBotRow(bot, key: ValueKey(bot.botId), onPress: () => _choose(bot.botId)),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) => Spine(
    start: RoundButton(
      Pic.back,
      label: _router.above is TalkRoute && !context.shellWidth.beside ? taskWords.backToTalk : t.conversation.back,
      onPress: () => _router.toBots(beside: context.shellWidth.beside),
    ),
    title: Semantics(header: true, child: Text(taskWords.all, maxLines: 1, overflow: TextOverflow.ellipsis)),
    child: Builder(
      builder: (context) => Select(
        _pick,
        builder: (context, lists, _) => SingleChildScrollView(
          padding: MediaQuery.paddingOf(context) + const EdgeInsets.fromLTRB(15, 12, 15, 0),
          child: _content(context, lists),
        ),
      ),
    ),
  );

  Widget _content(BuildContext context, _Lists lists) {
    final only = _only;
    final open = only == null
        ? lists.open.tasks
        : [
            for (final task in lists.open.tasks)
              if (task.botId == only) task,
          ];
    final waiting = [
      for (final task in open)
        if (waitsForOwner(task)) task,
    ];
    final underWay = [
      for (final task in open)
        if (!waitsForOwner(task)) task,
    ];
    final ended = lists.ended.tasks;
    final all = [...waiting, ...underWay, ...ended];
    final refusal = lists.open.refusal ?? lists.ended.refusal;
    final isWhole = lists.open.isRead && lists.ended.isRead;
    _rows.removeWhere((id, node) {
      if (all.any((task) => task.taskId == id)) return false;
      WidgetsBinding.instance.addPostFrameCallback((_) => node.dispose());
      return true;
    });
    _openFirst(all, isWhole: isWhole || refusal != null);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Align(
          alignment: AlignmentDirectional.centerStart,
          heightFactor: 1,
          child: BotFilter(only, all: taskWords.allBots, label: taskWords.filter, focusNode: _filter, onPress: _menu),
        ),
        ..._group(taskWords.waiting, waiting),
        ..._group(taskWords.underWay, underWay),
        ..._group(taskWords.finished, ended),
        if (refusal != null)
          UnderList(
            says: taskWords.notRead(whyNot(refusal)),
            isTrouble: true,
            act: t.conversation.retry,
            onPress: _client.readTasksAgain,
          )
        else if (!isWhole)
          UnderList(says: taskWords.loading)
        else if (lists.ended.hasOlder)
          UnderList(
            act: taskWords.older,
            onPress: () => _client.readOlderTasks(of: only),
          )
        else if (all.isEmpty)
          _Empty(only),
      ],
    );
  }

  List<Widget> _group(String name, List<Task> tasks) => tasks.isEmpty
      ? const []
      : [
          GroupName(name, key: ValueKey(name)),
          SheetRows(
            key: ValueKey('$name.'),
            under: 0,
            children: [
              for (final task in tasks)
                _Row(
                  task,
                  key: ValueKey(task.taskId),
                  focusNode: _rows[task.taskId] ??= FocusNode(debugLabel: 'the row of a task'),
                  selected: switch (_here) {
                    TaskRoute(:final taskId) => context.shellWidth.beside && taskId == task.taskId,
                    _ => false,
                  },
                  onPress: () => _router.go(TaskRoute(task.taskId, of: _only), beside: context.shellWidth.beside),
                ),
            ],
          ),
        ];
}

class _Row extends StatelessWidget {
  const _Row(this.task, {required this.focusNode, required this.selected, required this.onPress, super.key});
  final Task task;
  final FocusNode focusNode;
  final bool selected;
  final VoidCallback onPress;

  @override
  Widget build(BuildContext context) => Select(
    (state) => writerIn(state, task.botId),
    builder: (context, bot, _) {
      final color = context.fold.color;
      final look = TaskLook.of(task);
      final name = isolate(bot?.name ?? t.conversation.unknownBot);
      final hint = TextStyles.hint.copyWith(color: color.hint);
      return SheetRow(
        onPress: onPress,
        focusNode: focusNode,
        selected: selected,
        faceWidth: 34 + 11,
        face: bot == null
            ? const SizedBox(width: 34)
            : look.isOpen
            ? Avatar(bot, size: 34)
            : Avatar.still(bot, size: 34),
        end: Padding(
          padding: const EdgeInsets.only(left: 10),
          child: look.isOpen && task.steps.isNotEmpty
              ? TaskRing(done: stepsDone(task), of: task.steps.length, color: inkOf(context, bot), size: 22)
              : PicIcon(Pic.chevronRight, size: 17, color: color.hint),
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            Said(task.title, lines: 2, style: TextStyles.body.copyWith(color: color.text)),
            const SizedBox(height: 2),
            Now(
              (context, now) => Text.rich(
                TextSpan(
                  text: '$name · ',
                  children: [
                    TextSpan(
                      text: shortOf(task, name),
                      style: look.waitsForOwner
                          ? TextStyle(color: color.brand)
                          : look == TaskLook.failed
                          ? TextStyle(color: color.stoppedTalk)
                          : null,
                    ),
                    if (!look.isOpen) TextSpan(text: ' · ${noticedAt(task.since, now)}'),
                  ],
                ),
                style: hint,
              ),
            ),
          ],
        ),
      );
    },
  );
}

class _Empty extends StatelessWidget {
  const _Empty(this.only);
  final BotId? only;

  @override
  Widget build(BuildContext context) => Select(
    (state) => only == null ? null : writerIn(state, only!),
    builder: (context, bot, _) {
      final color = context.fold.color;
      final name = bot == null ? null : isolate(bot.name);
      return Padding(
        padding: const EdgeInsets.fromLTRB(9, 64, 9, 0),
        child: Column(
          children: [
            if (bot == null) PicIcon(Pic.tasks, size: 44, stroke: 1.5, color: color.hint) else Avatar(bot, size: 72),
            const SizedBox(height: 16),
            Semantics(
              header: true,
              child: Text(
                name == null ? taskWords.none : taskWords.noneOf(name),
                textAlign: TextAlign.center,
                style: TextStyles.space.copyWith(color: color.text),
              ),
            ),
            const SizedBox(height: 6),
            Text(
              name == null ? taskWords.noneHint : taskWords.noneOfHint(name),
              textAlign: TextAlign.center,
              style: TextStyles.body.copyWith(color: color.hint),
            ),
          ],
        ),
      );
    },
  );
}
