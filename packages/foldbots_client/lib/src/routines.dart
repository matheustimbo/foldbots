// The routines of the bots, as the client holds them: each once, by its id, whichever page or event
// brought it. `reduce.dart` changes them, and the screens read the list here.
import 'dart:convert';

import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import 'collections.dart';
import 'offers.dart';
import 'read.dart';
import 'state.dart';
import 'status.dart';

/// Whether the service tells of routines. When it does not, there is no word of them in the app.
bool hasRoutines(ClientState state) =>
    (state.serviceVersion ?? 0) >= routinesSince &&
    offers(state, AbilityKnown.routines);

/// It waits to begin, or began and did not end, also when this build does not know how far it came.
bool isRunOpen(RoutineRun run) => switch (run.progress) {
  MissedRun() => false,
  RunWork(:final state) => state is! TaskStateFinished,
  _ => true,
};

/// The run of a routine that waits or goes on. While there is one, the service runs no other.
RoutineRun? openRunOf(Routine routine) => [
  routine.lastRun,
  routine.openRun,
].find((run) => run != null && isRunOpen(run));

/// It is paused because its bot is not where it ran: it goes on once the owner gives it another place.
bool lostPlace(Routine routine) => switch (routine.state) {
  RoutinePause(:final why) =>
    why == PauseReasonKnown.botLeftChannel ||
        why == PauseReasonKnown.channelRemoved,
  _ => false,
};

/// What was read of the routines, from the newest page back.
final class RoutinePages {
  const RoutinePages({
    this.isRead = false,
    this.first,
    this.hasOlder = true,
    this.refusal,
  });

  /// The newest page was read.
  final bool isRead;

  /// The first routine of the page read last: the next one ends before it.
  final RoutineId? first;
  final bool hasOlder;

  /// Why the last read failed. No more is asked for until the owner asks again.
  final Reason? refusal;

  RoutinePages refused(Reason? refusal) => RoutinePages(
    isRead: isRead,
    first: first,
    hasOlder: hasOlder,
    refusal: refusal,
  );
}

/// The routines to show, in the order they were created.
final class RoutineList {
  const RoutineList(this.routines, {this.isRead = false, this.refusal});
  final List<Routine> routines;

  /// False while nothing says yet that the list is whole. What it had before a new connection stays.
  final bool isRead;

  /// Why the last read failed.
  final Reason? refusal;

  @override
  bool operator ==(Object other) =>
      other is RoutineList &&
      other.isRead == isRead &&
      other.refusal == refusal &&
      sameList(other.routines, routines);
  @override
  int get hashCode => Object.hash(isRead, refusal, Object.hashAll(routines));
}

/// What was read of the runs of one routine, the last one last.
final class HeldRuns {
  const HeldRuns({
    this.runs = const [],
    this.isRead = false,
    this.hasOlder = false,
    this.refusal,
  });
  final List<RoutineRun> runs;

  /// The newest page was read. What was held before a new connection stays until then.
  final bool isRead;

  /// There are more, still to be read.
  final bool hasOlder;

  /// Why the last read failed.
  final Reason? refusal;

  HeldRuns refused(Reason? refusal) => HeldRuns(
    runs: runs,
    isRead: isRead,
    hasOlder: hasOlder,
    refusal: refusal,
  );
}

/// What the owner last asked of a routine, or of a new one. It stays until the app said what came of it.
final class RoutineAct {
  const RoutineAct({
    required this.commandId,
    required this.command,
    required this.status,
    this.lastRun,
    this.made,
  });

  /// Null: it was never sent.
  final CommandId? commandId;
  final Command command;
  final ActStatus status;

  /// The last run that the routine had then.
  final RoutineRunId? lastRun;

  /// The routine that was created.
  final RoutineId? made;

  RoutineAct now(ActStatus status, [RoutineId? made]) => RoutineAct(
    commandId: commandId,
    command: command,
    status: status,
    lastRun: lastRun,
    made: made,
  );
}

/// Everything that the client holds of routines.
final class HeldRoutines {
  const HeldRoutines({
    this.byId = const {},
    this.faded = const {},
    this.pages = const RoutinePages(),
    this.zone,
    this.runs = const {},
    this.acts = const {},
  });

  /// As the service has them now, in the order they were created.
  final Map<RoutineId, Routine> byId;

  /// As they were before the last state read. One is shown until all are read again.
  final Map<RoutineId, Routine> faded;
  final RoutinePages pages;

  /// The time zone of the computer, which a new routine starts from.
  final ZoneName? zone;

  /// The runs of those whose page was open.
  final Map<RoutineId, HeldRuns> runs;

  /// By the routine they are about; null: a new one.
  final Map<RoutineId?, RoutineAct> acts;

  Routine? operator [](RoutineId id) => byId[id] ?? faded[id];

  RoutineList get list => _lists[this] ??= RoutineList(
    [
      ...{...faded, ...byId}.values,
    ],
    isRead: _isWhole,
    refusal: pages.refusal,
  );

  bool get _isWhole => pages.isRead && !pages.hasOlder;

  HeldRoutines copyWith({
    Map<RoutineId, Routine>? byId,
    Map<RoutineId, Routine>? faded,
    RoutinePages? pages,
    ZoneName? zone,
    Map<RoutineId, HeldRuns>? runs,
    Map<RoutineId?, RoutineAct>? acts,
  }) => HeldRoutines(
    byId: byId ?? this.byId,
    faded: faded ?? this.faded,
    pages: pages ?? this.pages,
    zone: zone ?? this.zone,
    runs: runs ?? this.runs,
    acts: acts ?? this.acts,
  );
}

/// The list made of each one held, so that each reader of a state does not make it again.
final _lists = Expando<RoutineList>();

// Changes

/// [held] without a word of the pages: they are of a state before.
HeldRoutines fadedRoutines(HeldRoutines held) => HeldRoutines(
  faded: {...held.faded, ...held.byId},
  zone: held.zone,
  runs: held.runs.map((id, held) => MapEntry(id, HeldRuns(runs: held.runs))),
  acts: held.acts,
);

HeldRoutines withRoutine(HeldRoutines held, Routine routine) =>
    held.copyWith(byId: held.byId.plus(routine.routineId, routine));

HeldRoutines withoutRoutine(HeldRoutines held, RoutineId id) => held.copyWith(
  byId: held.byId.minus(id),
  faded: held.faded.minus(id),
  runs: held.runs.minus(id),
);

/// A page of routines came.
HeldRoutines withRoutinesRead(
  HeldRoutines held,
  ReadRoutines command,
  RoutinesRead read,
) {
  // It is not the one before those held.
  if (command.before != held.pages.first) return held;
  final page = {for (final r in read.routines) r.routineId: r};
  final next = held.copyWith(
    // Those of the page come first, and as the page has them.
    byId: {...page, ...held.byId, ...page},
    zone: read.zone,
    pages: RoutinePages(
      isRead: true,
      first: read.routines.firstOrNull?.routineId ?? held.pages.first,
      // An empty page moves nothing: asking again would not either.
      hasOlder: read.hasOlder && page.isNotEmpty,
    ),
  );
  return next._isWhole
      ? next.copyWith(
          faded: const {},
          runs: held.runs.only((id, _) => next.byId.containsKey(id)),
        )
      : next;
}

/// A page of routines did not come. When the routine it was to end before was removed, the pages
/// begin again.
HeldRoutines withoutPage(HeldRoutines held, ReadRoutines read, Reason reason) =>
    held.copyWith(
      pages:
          reason == _gone &&
              read.before != null &&
              !held.byId.containsKey(read.before)
          ? const RoutinePages()
          : held.pages.refused(reason),
    );

HeldRoutines withRunsRefusal(
  HeldRoutines held,
  RoutineId id,
  Reason? refusal,
) => refusal == _gone
    ? withoutRoutine(held, id)
    : held.copyWith(
        runs: held.runs.plus(
          id,
          (held.runs[id] ?? const HeldRuns()).refused(refusal),
        ),
      );

/// A page of the runs of a routine came.
HeldRoutines withRunsRead(
  HeldRoutines held,
  ReadRoutineRuns command,
  RoutineRunsRead read,
) {
  final had = held.runs[command.routineId] ?? const HeldRuns();
  final older = command.before != null;
  if (older && command.before != had.runs.firstOrNull?.runId) return held;
  return held.copyWith(
    runs: held.runs.plus(
      command.routineId,
      HeldRuns(
        runs: [...read.runs, if (older) ...had.runs],
        isRead: true,
        // An empty page moves nothing: asking again would not either.
        hasOlder: read.hasOlder && read.runs.isNotEmpty,
      ),
    ),
  );
}

/// A run began to wait, or changed. One of a routine that is not held comes with its page.
HeldRoutines withRun(HeldRoutines held, RoutineRun run) {
  final routine = held.byId[run.routineId];
  if (routine == null) return held;
  final after = _withRun(routine, run);
  final runs = held.runs[run.routineId];
  return held.copyWith(
    byId: identical(after, routine)
        ? null
        : held.byId.plus(run.routineId, after),
    runs: runs == null || !runs.isRead
        ? null
        : held.runs.plus(run.routineId, _withRunAmong(runs, run)),
  );
}

/// The rule on `openRun` in the contract.
Routine _withRun(Routine routine, RoutineRun run) {
  var Routine(lastRun: last, openRun: open) = routine;
  if (last?.runId == run.runId) {
    last = run;
  } else if (open?.runId == run.runId) {
    open = isRunOpen(run) ? run : null;
  } else if (last == null || _due(run) > _due(last)) {
    if (last != null && isRunOpen(last)) open = last;
    last = run;
  } else {
    return routine;
  }
  return Routine(
    routineId: routine.routineId,
    revision: routine.revision,
    plan: routine.plan,
    state: routine.state,
    nextAt: routine.nextAt,
    lastRun: last,
    openRun: open,
    notices: routine.notices,
  );
}

/// One older than those held stays out while older ones are still to be read: it comes with its page.
HeldRuns _withRunAmong(HeldRuns held, RoutineRun run) {
  final runs = [...held.runs];
  final same = runs.indexWhere((r) => r.runId == run.runId);
  if (same >= 0) {
    runs[same] = run;
  } else {
    final after = runs.indexWhere((r) => _due(r) > _due(run));
    if (after == 0 && held.hasOlder) return held;
    runs.insert(after < 0 ? runs.length : after, run);
  }
  return HeldRuns(runs: runs, isRead: true, hasOlder: held.hasOlder);
}

int _due(RoutineRun run) => milliseconds(run.dueAt);

const _gone = Rejected(CommandRejectionKnown.routineNotFound);

// What the owner asks for

/// The routine that a command of the owner's is about, and null in it for a new one. Null: it is no
/// act on a routine.
(RoutineId?,)? routineOf(Command command) => switch (command) {
  CreateRoutine() => (null,),
  ChangeRoutine(:final routineId) ||
  PauseRoutine(:final routineId) ||
  ResumeRoutine(:final routineId) ||
  RunRoutine(:final routineId) ||
  RemoveRoutine(:final routineId) => (routineId,),
  _ => null,
};

/// The owner asked for something, on its way as [commandId]; null: it has no way.
HeldRoutines withRoutineAsked(
  HeldRoutines held,
  CommandId? commandId,
  Command command,
) {
  final id = routineOf(command)!.$1;
  return held.copyWith(
    acts: held.acts.plus(
      id,
      RoutineAct(
        commandId: commandId,
        command: command,
        status: commandId == null
            ? const Failed(Unheard.noAnswer)
            : const Sending(),
        lastRun: held[id ?? const RoutineId('')]?.lastRun?.runId,
      ),
    ),
  );
}

/// What came of it, when it is still the last thing asked of that routine.
HeldRoutines withRoutineAnswer(
  HeldRoutines held,
  CommandId commandId,
  Command command,
  Delivery status, [
  RoutineId? made,
]) {
  final id = routineOf(command)!.$1;
  final isGone = status is Failed && status.reason == _gone;
  final next = id != null && isGone ? withoutRoutine(held, id) : held;
  final act = held.acts[id];
  return act?.commandId != commandId
      ? next
      : next.copyWith(
          acts: held.acts.plus(
            id,
            act!.now(
              // One that is to be removed, and is not there, is gone.
              isGone && command is RemoveRoutine ? const Accepted() : status,
              made,
            ),
          ),
        );
}

/// What came of the acts whose answer was lost, by what the service says of the routine now.
/// [clock]: the client's.
HeldRoutines settledRoutines(HeldRoutines held, int clock) {
  var acts = held.acts;
  for (final MapEntry(key: id, value: act) in held.acts.entries) {
    if (act.status case Unsure(:final until)) {
      final routine = held.byId[id];
      if (routine == null && !held._isWhole) continue;
      final came =
          _cameOf(act, routine) ??
          (clock >= (until ?? 0) ? const Failed(Unheard.noAnswer) : null);
      if (came != null) acts = acts.plus(id, act.now(came));
    }
  }
  return identical(acts, held.acts) ? held : held.copyWith(acts: acts);
}

/// Null: nothing shows that it was done, and it may still be.
Delivery? _cameOf(RoutineAct act, Routine? routine) {
  final command = act.command;
  if (routine == null) {
    return command is RemoveRoutine ? const Accepted() : const Failed(_gone);
  }
  if (command is ChangeRoutine) {
    if (routine.revision == command.revision) return null;
    return jsonEncode(routine.plan.toJson()) ==
            jsonEncode(command.plan.toJson())
        ? const Accepted()
        : const Failed(Rejected(CommandRejectionKnown.routineChangedMeanwhile));
  }
  final isDone = switch (command) {
    PauseRoutine() => routine.state is RoutinePause,
    ResumeRoutine() => routine.state is RoutineStateActive,
    RunRoutine() => [routine.lastRun, routine.openRun].any(
      (run) => run?.cause == RunCauseKnown.owner && run?.runId != act.lastRun,
    ),
    _ => false,
  };
  return isDone ? const Accepted() : null;
}
