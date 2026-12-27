import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../store/display.dart';
import '../../store/memory.dart';
import '../../store/select.dart';
import '../../ui/toast.dart';
import '../../words/routines_pt_br.dart';
import '../../words/sentences.dart';
import '../../words/time.dart';
import 'routine_draft.dart';
import 'routine_facts.dart';

/// Says what came of what the owner asked of a routine, wherever they are, and goes to where that leads. What was not
/// done stays for the page of the routine while that is on screen.
class RoutineWatch extends StatefulWidget {
  const RoutineWatch({super.key});

  @override
  State<RoutineWatch> createState() => _RoutineWatchState();
}

class _RoutineWatchState extends State<RoutineWatch> {
  late final Shown _shown = ClientScope.of(context);
  late final Toaster _toaster = Toaster.of(context);
  late final AppRouter _router = RouterScope.of(context);
  late final RoutineDrafts _drafts = PageMemory.of(context).one(RoutineDrafts.new);
  late final Cancel _release;
  late HeldRoutines _heard = _shown.client.state.routines;

  /// The runs that the owner asked for and that did not end.
  late Set<RoutineRunId> _asked = _askedIn(_heard);

  @override
  void initState() {
    super.initState();
    _release = _shown.client.holdsUnsent(() => _drafts.open.keys.any(_drafts.isChanged));
    _shown.addListener(_look);
  }

  @override
  void dispose() {
    _shown.removeListener(_look);
    _release();
    super.dispose();
  }

  static Set<RoutineRunId> _askedIn(HeldRoutines held) => {
    for (final routine in held.byId.values)
      if (openRunOf(routine) case RoutineRun(:final runId, cause: RunCauseKnown.owner)) runId,
  };

  void _look() {
    final held = _shown.client.state.routines;
    if (identical(held, _heard)) return;
    _heard = held;
    _ended(held);
    for (final MapEntry(key: id, value: act) in held.acts.entries) {
      if (isInAir(act.status)) continue;
      final isHeard = act.status is Accepted ? _done(held, id, act) : _notDone(id, act);
      // The state is on its way to whoever listens: a command waits for it to be there.
      if (isHeard) scheduleMicrotask(() => _shown.client.heardRoutineAct(id));
    }
  }

  void _ended(HeldRoutines held) {
    final were = _asked;
    _asked = _askedIn(held);
    for (final routine in held.byId.values) {
      for (final run in [?routine.lastRun, ?routine.openRun]) {
        if (!were.contains(run.runId) || isRunOpen(run)) continue;
        final name = calledRoutine(routine.plan.name);
        final says = switch (run.progress) {
          RunWork(outcome: TaskOutcomeDone()) => routineWords.ended(name),
          RunWork(outcome: FailedTask()) => routineWords.endedBadly(name),
          _ => null,
        };
        if (says != null) _toaster.say(says);
      }
    }
  }

  bool _done(HeldRoutines held, RoutineId? id, RoutineAct act) {
    final routine = id == null ? null : held[id];
    final next = switch (routine?.nextAt) {
      null => null,
      final at => nextSays(at, deviceNow()),
    };
    final here = _router.value;
    switch (act.command) {
      case CreateRoutine():
        // A form of one that was removed meanwhile makes a new one too.
        final from = here is EditRoutineRoute && held[here.routineId] == null ? here.routineId : null;
        _drafts.drop(from);
        final of = switch (here) {
          NewRoutineRoute(:final of) => (of,),
          EditRoutineRoute(:final of) when from != null => (of,),
          _ => null,
        };
        _toaster.say(routineWords.wasMade);
        if (of == null) return true;
        // Back goes to the list, and not to a page for one more.
        final made = act.made;
        _later(() => _router.go(made == null ? RoutinesRoute(of: of.$1) : RoutineRoute(made, of: of.$1), beside: true));
      case ChangeRoutine():
        _drafts.drop(id);
        _toaster.say(routineWords.wasSaved(next));
        if (here is EditRoutineRoute && here.routineId == id) _later(_router.up);
      case PauseRoutine():
        _toaster.say(routineWords.wasPaused);
      case ResumeRoutine():
        _toaster.say(routineWords.wasResumed(next));
      case RemoveRoutine():
        _drafts.drop(id);
        _toaster.say(routineWords.wasRemoved);
        if (here case RoutineRoute(:final routineId, :final of) when routineId == id) {
          _later(() => context.shellWidth.beside ? _router.go(RoutinesRoute(of: of), beside: true) : _router.up());
        }
      default:
        break;
    }
    return true;
  }

  void _later(VoidCallback go) => scheduleMicrotask(() {
    if (mounted) go();
  });

  /// What did not work is said here when its page is not there to say it.
  bool _notDone(RoutineId? id, RoutineAct act) {
    final isThere = switch (_router.value) {
      NewRoutineRoute() => id == null,
      EditRoutineRoute(:final routineId) => routineId == id || id == null && _heard[routineId] == null,
      RoutineRoute(:final routineId) => routineId == id && _heard[routineId] != null,
      _ => false,
    };
    if (isThere) return false;
    final why = whyNot((act.status as Failed).reason);
    _toaster.say(switch (act.command) {
      CreateRoutine() => routineWords.notMade(why),
      ChangeRoutine() => routineWords.notSaved(why),
      RemoveRoutine() => routineWords.notRemoved(why),
      _ => why,
    }, stays: const Duration(seconds: 5));
    return true;
  }

  @override
  Widget build(BuildContext context) => const SizedBox.shrink();
}
