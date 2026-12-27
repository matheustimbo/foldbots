import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../shell/places.dart';
import '../../shell/spine.dart';
import '../../store/memory.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/icon.dart';
import '../../ui/menu.dart';
import '../../ui/menu_row.dart';
import '../../ui/page_buttons.dart';
import '../../ui/round_button.dart';
import '../../ui/rows.dart';
import '../../ui/said.dart';
import '../../words/routines_pt_br.dart';
import '../../words/sentences.dart';
import '../../words/time.dart';
import '../../words/words.dart';
import '../tasks/side_list.dart';
import 'routine_draft.dart';
import 'routine_facts.dart';

/// The routines of the bots, where the list stands: those that need the owner, those that run, and those in pause. What
/// a row opens stands over it on a phone, and beside it with more room.
class RoutinesScreen extends StatefulWidget {
  const RoutinesScreen({super.key});

  @override
  State<RoutinesScreen> createState() => _RoutinesScreenState();
}

BotId? _onlyOf(AppRoute route) => switch (route) {
  RoutinesRoute(:final of) ||
  RoutineRoute(:final of) ||
  EditRoutineRoute(:final of) ||
  NewRoutineRoute(:final of) => of,
  _ => null,
};

RoutineId? _openIn(AppRoute route) => switch (route) {
  RoutineRoute(:final routineId) || EditRoutineRoute(:final routineId) => routineId,
  _ => null,
};

class _RoutinesScreenState extends State<RoutinesScreen> {
  late final _router = RouterScope.of(context);
  late AppRoute _here = _router.value;
  final _filter = FocusNode(debugLabel: 'whose routines the list has');
  final _new = FocusNode(debugLabel: 'the button of a new routine');
  final _rows = <RoutineId, FocusNode>{};

  BotId? get _only => _onlyOf(_here);

  @override
  void initState() {
    super.initState();
    _router.addListener(_moved);
  }

  @override
  void dispose() {
    _router.removeListener(_moved);
    _filter.dispose();
    _new.dispose();
    for (final row in _rows.values) {
      row.dispose();
    }
    super.dispose();
  }

  void _moved() {
    final now = _router.value;
    if (!now.isRoutines) return;
    final from = _router.last;
    setState(() => _here = now);
    if (now is! RoutinesRoute) return;
    // Back from a page, the focus is on what opened it.
    final node = switch (from) {
      RoutineRoute(:final routineId) => _rows[routineId],
      NewRoutineRoute() => _new,
      _ => null,
    };
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final focus = FocusManager.instance.primaryFocus;
      if (mounted && (focus == null || focus is FocusScopeNode)) node?.requestFocus();
    });
  }

  bool _isGoing = false;

  /// Beside the list there is always one open: the first, until the owner opens another.
  void _openFirst(List<Routine> all, {required bool isWhole}) {
    if (_isGoing || !isWhole || all.isEmpty || _here is! RoutinesRoute || !context.shellWidth.beside) return;
    _isGoing = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _isGoing = false;
      if (!mounted || _router.value != _here || !context.shellWidth.beside) return;
      _router.go(RoutineRoute(all.first.routineId, of: _only), beside: true);
    });
  }

  void _choose(BotId? of) {
    MenuLayer.of(context).close();
    if (of == _only) return;
    // Beside the list the way is replaced, and on a phone too: another choice is no other page.
    _router.go(RoutinesRoute(of: of), beside: true);
  }

  /// Each bot that has one.
  void _menu() {
    final state = ClientScope.of(context).state;
    final having = {for (final routine in state.routines.list.routines) routine.plan.botId};
    MenuLayer.of(context).open(
      opener: _filter,
      label: routineWords.of,
      rows: (_) => SheetRows.bare(
        children: [
          MenuRow(icon: Pic.clock, name: routineWords.allBots, onPress: () => _choose(null)),
          for (final bot in state.bots)
            if (having.contains(bot.botId))
              FilterBotRow(bot, key: ValueKey(bot.botId), onPress: () => _choose(bot.botId)),
        ],
      ),
    );
  }

  void _make([RoutineDraft? example]) {
    if (_here is NewRoutineRoute) return;
    if (example != null) PageMemory.of(context).one(RoutineDrafts.new).open[null] = example;
    _router.go(NewRoutineRoute(of: _only), beside: context.shellWidth.beside);
  }

  @override
  Widget build(BuildContext context) => Spine(
    start: RoundButton(
      Pic.back,
      label: _router.above is TalkRoute && !context.shellWidth.beside ? routineWords.backToTalk : t.conversation.back,
      onPress: () => _router.toBots(beside: context.shellWidth.beside),
    ),
    title: Semantics(header: true, child: Text(routineWords.all, maxLines: 1, overflow: TextOverflow.ellipsis)),
    foot: Center(
      heightFactor: 1,
      child: MainButton(routineWords.create, focusNode: _new, onPress: _make),
    ),
    child: Builder(
      builder: (context) => Select(
        (state) => state.routines.list,
        builder: (context, list, _) => SingleChildScrollView(
          padding: MediaQuery.paddingOf(context) + const EdgeInsets.fromLTRB(15, 12, 15, 0),
          child: _content(context, list),
        ),
      ),
    ),
  );

  Widget _content(BuildContext context, RoutineList list) {
    final only = _only;
    final groups = <RoutineGroup, List<Routine>>{};
    for (final routine in list.routines) {
      if (only == null || routine.plan.botId == only) (groups[RoutineGroup.of(routine)] ??= []).add(routine);
    }
    final all = [for (final group in RoutineGroup.values) ...?groups[group]];
    _rows.removeWhere((id, node) {
      if (all.any((routine) => routine.routineId == id)) return false;
      WidgetsBinding.instance.addPostFrameCallback((_) => node.dispose());
      return true;
    });
    final refusal = list.refusal;
    _openFirst(all, isWhole: list.isRead || refusal != null);
    final isFirst = list.isRead && list.routines.isEmpty;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (!isFirst || only != null)
          Align(
            alignment: AlignmentDirectional.centerStart,
            heightFactor: 1,
            child: BotFilter(
              only,
              all: routineWords.allBots,
              label: routineWords.filter,
              focusNode: _filter,
              onPress: _menu,
            ),
          ),
        for (final group in RoutineGroup.values)
          if (groups[group] case final routines?) ...[
            GroupName(group.name, key: ValueKey(group)),
            SheetRows(
              key: ValueKey((group, 'rows')),
              under: 0,
              children: [
                for (final routine in routines)
                  _Row(
                    routine,
                    key: ValueKey(routine.routineId),
                    focusNode: _rows[routine.routineId] ??= FocusNode(debugLabel: 'the row of a routine'),
                    needsYou: group == RoutineGroup.needsYou,
                    selected: context.shellWidth.beside && _openIn(_here) == routine.routineId,
                    onPress: () =>
                        _router.go(RoutineRoute(routine.routineId, of: _only), beside: context.shellWidth.beside),
                  ),
              ],
            ),
          ],
        if (refusal != null)
          UnderList(
            says: routineWords.notRead(whyNot(refusal)),
            isTrouble: true,
            act: t.conversation.retry,
            onPress: ClientScope.of(context).client.readRoutinesAgain,
          )
        else if (!list.isRead)
          UnderList(says: routineWords.loading)
        else if (isFirst)
          _First(onExample: _make)
        else if (all.isEmpty)
          Select(
            (state) => only == null ? null : writerIn(state, only)?.name,
            builder: (context, name, _) =>
                UnderList(says: routineWords.noneOf(isolate(name ?? t.conversation.unknownBot))),
          ),
      ],
    );
  }
}

class _Row extends StatelessWidget {
  const _Row(
    this.routine, {
    required this.focusNode,
    required this.needsYou,
    required this.selected,
    required this.onPress,
    super.key,
  });
  final Routine routine;
  final FocusNode focusNode;
  final bool needsYou;
  final bool selected;
  final VoidCallback onPress;

  @override
  Widget build(BuildContext context) => Select(
    (state) => writerIn(state, routine.plan.botId),
    builder: (context, bot, _) {
      final color = context.fold.color;
      final name = isolate(bot?.name ?? t.conversation.unknownBot);
      final hint = TextStyles.hint.copyWith(color: color.hint);
      return SheetRow(
        onPress: onPress,
        focusNode: focusNode,
        selected: selected,
        faceWidth: 34 + 11,
        face: bot == null ? const SizedBox(width: 34) : Avatar.still(bot, size: 34),
        end: Padding(
          padding: const EdgeInsets.only(left: 10),
          child: PicIcon(Pic.chevronRight, size: 17, color: color.hint),
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            Said(calledRoutine(routine.plan.name), lines: 2, style: TextStyles.body.copyWith(color: color.text)),
            const SizedBox(height: 2),
            Text('$name · ${whenRuns(routine.plan.schedule)}', style: hint),
            Now(
              (context, now) => switch (shortSays(routine, name, now)) {
                null => const SizedBox.shrink(),
                final says => Padding(
                  padding: const EdgeInsets.only(top: 1),
                  child: Text(says, style: needsYou ? hint.copyWith(color: color.brand) : hint),
                ),
              },
            ),
          ],
        ),
      );
    },
  );
}

/// Before there is one: what a routine is, and a few to begin with.
class _First extends StatelessWidget {
  const _First({required this.onExample});
  final ValueChanged<RoutineDraft> onExample;

  @override
  Widget build(BuildContext context) => Select(
    (state) => state.bots,
    same: identical,
    builder: (context, bots, _) {
      final color = context.fold.color;
      Bot? faceOf(int i) => bots.isEmpty ? null : bots[i % bots.length];
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(10, 34, 10, 2),
            child: Column(
              children: [
                if (bots.lastOrNull case final bot?)
                  Avatar(bot, size: 86)
                else
                  PicIcon(Pic.clock, size: 44, stroke: 1.5, color: color.hint),
                const SizedBox(height: 18),
                Semantics(
                  header: true,
                  child: Text(
                    routineWords.firstHead,
                    textAlign: TextAlign.center,
                    style: TextStyles.space.copyWith(color: color.text),
                  ),
                ),
                const SizedBox(height: 6),
                Text(
                  routineWords.firstSays,
                  textAlign: TextAlign.center,
                  style: TextStyles.body.copyWith(color: color.hint),
                ),
              ],
            ),
          ),
          GroupName(routineWords.startWith),
          SheetRows(
            under: 0,
            children: [
              for (final (i, example) in routineExamples.indexed)
                SheetRow(
                  key: ValueKey(i),
                  onPress: () => onExample(RoutineDraft.example(example)),
                  faceWidth: 34 + 11,
                  face: switch (faceOf(i)) {
                    null => PicIcon(Pic.clock, size: 21, color: color.hint),
                    final bot => Avatar.still(bot, size: 32),
                  },
                  end: Padding(
                    padding: const EdgeInsets.only(left: 10),
                    child: PicIcon(Pic.chevronRight, size: 17, color: color.hint),
                  ),
                  child: RowWords(
                    name: example.does,
                    says: Text(capital('${daysSay(example.days)} ${atHour(example.hour, 0)}')),
                  ),
                ),
            ],
          ),
        ],
      );
    },
  );
}
