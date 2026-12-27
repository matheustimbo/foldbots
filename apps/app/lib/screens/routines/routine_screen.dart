import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
import '../../ui/page_frame.dart';
import '../../ui/peek.dart';
import '../../ui/pill.dart';
import '../../ui/press.dart';
import '../../ui/rows.dart';
import '../../ui/said.dart';
import '../../words/routines_pt_br.dart';
import '../../words/sentences.dart';
import '../../words/time.dart';
import '../../words/words.dart';
import '../tasks/state_box.dart';
import '../tasks/task_ring.dart';
import 'routine_facts.dart';
import 'routine_removal.dart';

typedef _View = ({
  Routine? routine,
  Bot? bot,

  /// The name of its channel. Null: it runs in the bot's conversation, or nowhere.
  String? channel,
  bool isInTalk,
  HeldRuns runs,
  RoutineAct? act,
  Reason? refusal,
  bool isRead,
  bool hasTalk,
  int? ahead,
});

/// One routine: how it is, what it does and when, and its last times.
class RoutineScreen extends StatefulWidget {
  const RoutineScreen(this.route, {super.key});
  final RoutineRoute route;

  @override
  State<RoutineScreen> createState() => _RoutineScreenState();
}

class _RoutineScreenState extends State<RoutineScreen> {
  late final _router = RouterScope.of(context);
  late final _client = ClientScope.of(context).client;
  Cancel? _release;

  /// From where it was opened, which does not change while the page goes away.
  late final _above = _router.above;

  RoutineId get _id => widget.route.routineId;

  @override
  void initState() {
    super.initState();
    onceHere(() => _release = _client.showRoutineRuns(_id));
  }

  @override
  void dispose() {
    _release?.call();
    super.dispose();
  }

  _View _pick(ClientState state) {
    final held = state.routines;
    final routine = held[_id];
    final plan = routine?.plan;
    return (
      routine: routine,
      bot: plan == null ? null : writerIn(state, plan.botId),
      channel: plan == null ? null : channelCalled(state, plan.channelId),
      isInTalk: plan != null && channelOfBot(state, plan.botId)?.channelId == plan.channelId,
      runs: held.runs[_id] ?? const HeldRuns(),
      act: held.acts[_id],
      refusal: held.list.refusal,
      isRead: held.list.isRead,
      hasTalk: plan != null && channelOfBot(state, plan.botId) != null,
      ahead: switch (plan?.schedule) {
        final WeeklySchedule schedule => aheadOf(schedule.zone, [routine!, ...held.list.routines]),
        _ => null,
      },
    );
  }

  void _toTalk(ChannelId channelId) {
    final beside = context.shellWidth.beside;
    // On a phone the conversation it was opened from is the page before this one.
    if (!beside && _router.above == TalkRoute(channelId)) return _router.up();
    _router.go(TalkRoute(channelId), beside: beside);
  }

  void _toBot(BotId botId) {
    final talk = channelOfBot(ClientScope.of(context).state, botId);
    if (talk != null) _toTalk(talk.channelId);
  }

  void _edit() => _router.go(EditRoutineRoute(_id, of: widget.route.of), beside: context.shellWidth.beside);

  @override
  Widget build(BuildContext context) => PageFrame(
    title: routineWords.one,
    back: _above is TalkRoute ? routineWords.backToTalk : routineWords.back,
    onBack: context.shellWidth.beside ? null : _router.up,
    child: Select(_pick, builder: (context, view, _) => _content(context, view)),
  );

  Widget _content(BuildContext context, _View view) {
    final routine = view.routine;
    if (routine == null) return _missing(context, view);
    const w = routineWords;
    final Routine(:plan, :state) = routine;
    final bot = view.bot;
    final name = isolate(bot?.name ?? t.conversation.unknownBot);
    final schedule = plan.schedule;
    final isLost = lostPlace(routine);
    final canEdit = scheduleSays(schedule) != null;
    final act = view.act;
    final asked = act != null && isInAir(act.status) ? act.command : null;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _Headline(plan.name, bot: bot, name: name),
        ?_stateBox(view, routine, name),
        Now(
          (context, now) => _Facts([
            (w.request, plan.text, null),
            (
              w.when,
              whenRuns(schedule),
              schedule is WeeklySchedule && scheduleSays(schedule) != null ? zoneOf(schedule, view.ahead) : null,
            ),
            if ((state, routine.nextAt) case (RoutineStateActive(), final at?))
              (w.nextTime, capital(nextSays(at, now)), null),
            (
              w.result,
              view.isInTalk
                  ? w.inTalk(name)
                  : view.channel == null
                  ? w.placeGone
                  : w.inChannel(view.channel!),
              null,
            ),
          ]),
        ),
        const SizedBox(height: 9),
        Row(
          spacing: 9,
          children: [
            if (state is RoutineStateActive)
              _Half(w.pauseIt, onPress: asked == null ? () => _client.pauseRoutine(_id) : null)
            else if (state is RoutinePause && !isLost)
              _Half(w.resume, strong: true, onPress: asked == null ? () => _client.resumeRoutine(_id) : null),
            if (canEdit) _Half(w.edit, onPress: _edit),
          ],
        ),
        if (act?.status case Failed(:final reason))
          Padding(
            padding: const EdgeInsets.only(top: 9),
            child: Trouble(
              act!.command is RemoveRoutine
                  ? w.notRemoved(whyNot(reason))
                  : act.command is ChangeRoutine
                  ? w.notSaved(whyNot(reason))
                  : whyNot(reason),
            ),
          ),
        if (act?.status is Unsure)
          Padding(
            padding: const EdgeInsets.only(top: 9),
            child: Semantics(
              container: true,
              liveRegion: true,
              child: Text(w.notKnownYet, style: TextStyles.hint, textAlign: TextAlign.center),
            ),
          ),
        if (!isLost) ...[const SizedBox(height: 9), _RunNow(routine, name: name, asked: asked, onRun: _run)],
        _Cap(w.last),
        _LastTimes(view.runs, routineId: _id, ink: inkOf(context, bot), onOpen: _toTalk),
        Padding(
          padding: const EdgeInsets.only(top: 17),
          child: RoutineRemoval(routine, key: ValueKey(_id), isBusy: asked is RemoveRoutine),
        ),
      ],
    );
  }

  void _run() => _client.runRoutine(_id);

  Widget? _stateBox(_View view, Routine routine, String name) {
    const w = routineWords;
    final open = openRunOf(routine);
    final asks = runAwaitsOwner(open);
    final stopped = context.fold.color.stoppedTalk;
    final box = switch (routine.state) {
      RoutinePause(why: PauseReasonKnown.failures) => StateBox(
        pic: Pic.alert,
        ink: stopped,
        head: w.failuresHead,
        says: w.failuresSays,
        act: view.hasTalk ? w.talkTo(name) : null,
        onAct: () => _toBot(routine.plan.botId),
      ),
      RoutinePause(:final why) when lostPlace(routine) => StateBox(
        pic: Pic.alert,
        ink: stopped,
        head: why == PauseReasonKnown.channelRemoved ? w.removedHead : w.leftHead(name, view.channel),
        says: w.lostSays,
        act: scheduleSays(routine.plan.schedule) == null ? null : w.choosePlace,
        onAct: _edit,
      ),
      RoutinePause() => StateBox(pic: Pic.pause, head: w.pausedHead, says: w.pausedSays),
      _ => null,
    };
    final question = !asks
        ? null
        : StateBox(
            pic: Pic.talk,
            head: w.asksHead(name),
            says: switch (open!.progress) {
              RunWork(state: Suspension(reason: SuspendReasonKnown.stepsLeft)) => w.stepsLeftHint,
              _ => w.awaitsHint,
            },
            act: w.answer,
            onAct: () => _toTalk((open.progress as RunWork).channelId),
            isFolded: true,
          );
    if (box == null && question == null) return null;
    return Padding(
      padding: const EdgeInsets.only(bottom: 13),
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, spacing: 9, children: [?question, ?box]),
    );
  }

  Widget _missing(BuildContext context, _View view) {
    final color = context.fold.color;
    final hint = TextStyles.body.copyWith(color: context.talk.support);
    final refusal = view.refusal;
    if (!view.isRead && refusal == null) {
      return Semantics(
        container: true,
        liveRegion: true,
        child: Text(routineWords.loading, textAlign: TextAlign.center, style: hint),
      );
    }
    return Column(
      children: [
        const SizedBox(height: 44),
        Semantics(
          container: true,
          liveRegion: true,
          child: Text(
            view.isRead ? routineWords.gone : routineWords.notRead(whyNot(refusal!)),
            textAlign: TextAlign.center,
            style: TextStyles.answered.copyWith(color: color.text),
          ),
        ),
        const SizedBox(height: 6),
        if (view.isRead)
          Text(routineWords.goneHint, textAlign: TextAlign.center, style: hint)
        else
          BoxAct(t.conversation.retry, onPress: _client.readRoutinesAgain),
      ],
    );
  }
}

class _Headline extends StatelessWidget {
  const _Headline(this.called, {required this.bot, required this.name});
  final String called;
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
                  calledRoutine(called),
                  style: TextStyles.space.copyWith(color: context.fold.color.text, fontSize: 19, height: 1.25),
                ),
              ),
              const SizedBox(height: 2),
              Text(
                [name, if (bot?.job case final job?) isolate(job)].join(' · '),
                style: TextStyles.hint.copyWith(color: context.talk.support),
              ),
            ],
          ),
        ),
      ],
    ),
  );
}

class _Cap extends StatelessWidget {
  const _Cap(this.says);
  final String says;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(4, 20, 4, 9),
    child: Semantics(
      header: true,
      child: Text(says, style: TextStyles.group.copyWith(color: context.talk.support)),
    ),
  );
}

/// What the routine is, line by line: the name of each, what it is, and what is said under that.
class _Facts extends StatelessWidget {
  const _Facts(this.facts);
  final List<(String, String, String?)> facts;

  static const _nameRoom = 100.0;

  /// From letters of this size on, a name goes over what it names.
  static const _large = 1.4;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final support = context.talk.support;
    final isLarge = MediaQuery.textScalerOf(context).scale(16) / 16 >= _large;
    Widget line((String, String, String?) fact) {
      final (name, says, under) = fact;
      final names = Text(
        name,
        style: TextStyles.choice.copyWith(color: support, fontWeight: FontWeight.w400),
      );
      final value = Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Said(
            says,
            style: TextStyles.choice.copyWith(color: color.text, fontWeight: FontWeight.w400, height: 1.45),
          ),
          if (under != null) Text(under, style: TextStyles.hint.copyWith(color: support)),
        ],
      );
      return MergeSemantics(
        child: Padding(
          padding: const EdgeInsets.symmetric(vertical: 12),
          child: isLarge
              ? Column(crossAxisAlignment: CrossAxisAlignment.stretch, spacing: 3, children: [names, value])
              : Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    SizedBox(width: _nameRoom, child: names),
                    Expanded(child: value),
                  ],
                ),
        ),
      );
    }

    return WashBox(
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: SheetRow.side),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            for (final (i, fact) in facts.indexed) ...[
              if (i > 0)
                SizedBox(
                  height: Sizes.border,
                  child: ColoredBox(color: color.divider),
                ),
              line(fact),
            ],
          ],
        ),
      ),
    );
  }
}

/// One of two acts side by side.
class _Half extends StatelessWidget {
  const _Half(this.says, {required this.onPress, this.strong = false});
  final String says;

  /// Null: it does nothing for now.
  final VoidCallback? onPress;
  final bool strong;

  @override
  Widget build(BuildContext context) => Expanded(
    child: Press(
      onPress: onPress ?? () {},
      dim: onPress == null,
      radius: PillFace.radius,
      focusOutside: true,
      child: PillFace(says, taken: strong, least: 48),
    ),
  );
}

/// Runs it once, and says why it cannot while it runs.
class _RunNow extends StatelessWidget {
  const _RunNow(this.routine, {required this.name, required this.asked, required this.onRun});
  final Routine routine;
  final String name;

  /// What the owner asked of the routine a moment ago.
  final Command? asked;
  final VoidCallback onRun;

  @override
  Widget build(BuildContext context) {
    const w = routineWords;
    final open = openRunOf(routine);
    final (pic, says, under) = asked is RunRoutine
        ? (Pic.clock, w.runNow, w.asking)
        : open == null
        ? (Pic.strength, w.runNow, routine.state is RoutinePause ? w.runPausedHint : w.runNowHint)
        : open.progress is RunProgressUnknown
        ? (Pic.clock, w.runsNow, w.runningHint)
        : (Pic.clock, openSays(open, name), open.progress is RunProgressWaiting ? w.turnHint : w.runningHint);
    final canRun = open == null && asked == null;
    return SheetRows(
      under: 0,
      children: [
        Semantics(
          liveRegion: !canRun,
          child: PlateRow(icon: pic, name: says, says: Text(under), arrow: canRun, onPress: canRun ? onRun : null),
        ),
      ],
    );
  }
}

/// What came of the last times, the newest first. One that ran opens its conversation.
class _LastTimes extends StatelessWidget {
  const _LastTimes(this.runs, {required this.routineId, required this.ink, required this.onOpen});
  final HeldRuns runs;
  final RoutineId routineId;

  /// Of the bot.
  final Color ink;
  final ValueChanged<ChannelId> onOpen;

  @override
  Widget build(BuildContext context) {
    const w = routineWords;
    final client = ClientScope.of(context).client;
    final support = context.talk.support;
    final hint = TextStyles.hint.copyWith(color: support);
    final refusal = runs.refusal;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (runs.runs.isNotEmpty)
          Now(
            (context, now) => SheetRows(
              under: 0,
              children: [
                for (final line in linesOf(ClientScope.of(context).state, runs.runs, now))
                  SheetRow(
                    key: ValueKey(line.id),
                    onPress: switch (line.opens) {
                      null => null,
                      final channel => () => onOpen(channel),
                    },
                    face: _sign(context, line.sign),
                    end: line.opens == null
                        ? null
                        : Padding(
                            padding: const EdgeInsets.only(left: 10),
                            child: PicIcon(Pic.chevronRight, size: 15, color: support),
                          ),
                    child: RowWords(name: line.when, says: line.says == null ? null : Text(line.says!)),
                  ),
              ],
            ),
          ),
        if (refusal != null) ...[
          const SizedBox(height: 6),
          Trouble(w.runsNotRead(whyNot(refusal))),
          Center(heightFactor: 1, child: BoxAct(t.conversation.retry, onPress: client.readRoutinesAgain)),
        ] else if (!runs.isRead && runs.runs.isEmpty)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 4),
            child: Semantics(container: true, liveRegion: true, child: Text(w.loadingRuns, style: hint)),
          )
        else if (runs.runs.isEmpty)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 4),
            child: Text(w.never, style: hint),
          )
        else if (runs.hasOlder)
          Center(heightFactor: 1, child: BoxAct(w.older, onPress: () => client.readOlderRuns(routineId))),
      ],
    );
  }

  Widget _sign(BuildContext context, RunSign sign) {
    final color = context.fold.color;
    if (sign == RunSign.running) {
      return SizedBox(
        width: 19,
        child: Center(
          child: DecoratedBox(
            decoration: BoxDecoration(color: ink, shape: BoxShape.circle),
            child: const SizedBox.square(dimension: 9),
          ),
        ),
      );
    }
    return switch (sign.pic) {
      null => const SizedBox(width: 19),
      final pic => PicIcon(
        pic,
        size: 19,
        stroke: 1.75,
        color: switch (sign) {
          RunSign.ok => color.finished,
          RunSign.failed => color.stoppedTalk,
          _ => context.talk.support,
        },
      ),
    };
  }
}
