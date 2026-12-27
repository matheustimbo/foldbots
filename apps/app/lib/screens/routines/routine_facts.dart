import 'package:foldbots_client/foldbots_client.dart';

import '../../text/names.dart';
import '../../ui/icon.dart';
import '../../words/routines_pt_br.dart';
import '../../words/tasks_pt_br.dart';
import '../../words/time.dart';
import '../../words/words.dart';

// What the app says of a routine and of its runs, and nothing it draws. A state, a reason or a schedule that this build
// does not know says only what is sure of it.

/// The groups of the list, in their order.
enum RoutineGroup {
  needsYou,
  active,
  paused,

  /// In a state that this version does not know.
  others;

  String get name => switch (this) {
    needsYou => routineWords.needsYou,
    active => routineWords.active,
    paused => routineWords.paused,
    others => routineWords.others,
  };

  static RoutineGroup of(Routine routine) => switch (routine.state) {
    RoutinePause(:final why) when why is PauseReasonKnown && why != PauseReasonKnown.owner => needsYou,
    _ when runAwaitsOwner(openRunOf(routine)) => needsYou,
    RoutinePause() => paused,
    RoutineStateActive() => active,
    RoutineStateUnknown() => others,
  };
}

/// Its bot asked, or stopped with steps undone and may have asked.
bool runAwaitsOwner(RoutineRun? run) => switch (run?.progress) {
  RunWork(state: Suspension(:final reason)) =>
    reason == SuspendReasonKnown.awaitingAuthorization || reason == SuspendReasonKnown.stepsLeft,
  _ => false,
};

/// The name of a routine, isolated, and the app's own words when there is nothing to be seen in it.
String calledRoutine(String name) => switch (displayName(name)) {
  '' => routineWords.unnamed,
  final shown => isolate(shown),
};

/// The name of a channel in a sentence, or null for one that is not there or has none.
String? channelCalled(ClientState state, ChannelId id) => switch (channelById(state, id)?.name) {
  null => null,
  final name => isolate(t.channel.named(displayName(name))),
};

/// "De segunda a sexta às 8h".
String whenRuns(RoutineSchedule schedule) => switch (scheduleSays(schedule)) {
  null => routineWords.unknownTimes,
  final says => capital(says),
};

/// How it is, in the list. Null: there is nothing sure to say. [name]: the bot's, isolated.
String? shortSays(Routine routine, String name, DateTime now) {
  final open = openRunOf(routine);
  final pause = switch (routine.state) {
    RoutinePause(:final why) => why,
    _ => null,
  };
  switch (pause) {
    case PauseReasonKnown.failures:
      return routineWords.pausedByFailures;
    case PauseReasonKnown.botLeftChannel:
      return routineWords.pausedByLeaving(name);
    case PauseReasonKnown.channelRemoved:
      return routineWords.pausedByRemoval;
    default:
  }
  // One in pause may run too, when the owner asks for it.
  if (open != null && open.progress is! RunProgressUnknown) return openSays(open, name);
  if (pause != null) return routineWords.paused;
  return switch (routine.nextAt) {
    null => null,
    final at => routineWords.next(nextSays(at, now)),
  };
}

/// How a run that did not end goes, in a few words.
String openSays(RoutineRun run, String name) => switch (run.progress) {
  RunWork(state: TaskStateRunning()) => routineWords.runsNow,
  RunWork(state: Suspension(:final reason)) => switch (reason) {
    SuspendReasonKnown.awaitingAuthorization || SuspendReasonKnown.stepsLeft => routineWords.waitsForYou,
    SuspendReasonKnown.rateLimited => taskWords.waitsForLimit,
    SuspendReasonKnown.botPaused => taskWords.paused(name),
    SuspendReasonKnown.serverOffline => taskWords.offline,
    SuspendReasonUnknown() => routineWords.held,
  },
  RunWork(state: TaskStateUnknown()) => routineWords.held,
  _ => routineWords.waitsTurn,
};

/// By how many minutes this device's clock is ahead of the one of [zone], with the day: what a next time says of it, for
/// no table of zones is in the app. Of two zones a day apart that fit what it says, it is the one of this device. Null:
/// neither is, or no routine tells.
int? aheadOf(ZoneName zone, Iterable<Routine> routines) {
  var mayBeOurs = false;
  for (final Routine(:plan, :nextAt) in routines) {
    final schedule = plan.schedule;
    if (schedule is! WeeklySchedule || schedule.zone != zone || nextAt == null) continue;
    final here = DateTime.tryParse(nextAt.value)?.toLocal();
    if (here == null) continue;
    final apart = here.hour * 60 + here.minute - schedule.hour * 60 - schedule.minute;
    final days = daysOf(schedule);
    final fits = [
      for (final day in const [-1, 0, 1])
        // There it is that many days before the day it is here, which has to be one of the plan's.
        if (days == null || days.contains(DateTime.utc(here.year, here.month, here.day - day).weekday))
          if (here.timeZoneOffset.inMinutes - apart - day * _day case >= _west && <= _east) apart + day * _day,
    ];
    if (fits.length == 1) return fits.single;
    mayBeOurs |= fits.contains(0);
  }
  return mayBeOurs ? 0 : null;
}

const _day = 24 * 60;

/// No clock that people live by is further from the universal one, in minutes.
const _west = -11 * 60;
const _east = 14 * 60;

/// The zone in plain words, and the hour on this device's clock when that is another.
String zoneOf(WeeklySchedule schedule, int? ahead) {
  final zone = zoneSays(schedule.zone);
  if (ahead == null || ahead == 0) return zone;
  final whole = schedule.hour * 60 + schedule.minute + ahead;
  final here = whole % _day;
  return '$zone · ${routineWords.here(here ~/ 60, here % 60, (whole / _day).floor())}';
}

/// Whether [routine] began by its schedule today, by a clock that this device's is [ahead] of, and so begins no more until
/// tomorrow. [history]: what is held of its runs. Null: what is known does not tell.
bool? beganToday(Routine routine, HeldRuns? history, {required int ahead, required DateTime now, ZoneName? zone}) {
  DateTime there(DateTime at) => at.toLocal().subtract(Duration(minutes: ahead));
  DateTime dayOf(DateTime at) => DateTime.utc(there(at).year, there(at).month, there(at).day);
  final today = dayOf(now);
  // When it began, or was to begin. Null: it waits, or nothing is known of it.
  DateTime? whenOf(RoutineRun run) => switch (run.progress) {
    RunWork(:final startedAt) => DateTime.tryParse(startedAt.value),
    MissedRun() => DateTime.tryParse(run.dueAt.value),
    _ => null,
  };
  // Those due before one that began had begun too. One that did not run tells nothing of those before it.
  bool endsBefore(RoutineRun run) =>
      run.progress is RunWork &&
      switch (whenOf(run)) {
        null => false,
        final at => dayOf(at).isBefore(today),
      };
  final runs = history?.runs ?? const <RoutineRun>[];
  for (final run in [?routine.lastRun, ?routine.openRun, ...runs]) {
    if (run.progress is RunWork && run.cause == RunCauseKnown.schedule && whenOf(run) != null) {
      if (dayOf(whenOf(run)!) == today) return true;
    }
  }
  // Its next time passes over a day that is used up.
  final nextAt = DateTime.tryParse(routine.nextAt?.value ?? '');
  if (routine.plan.schedule case final WeeklySchedule plan when nextAt != null && plan.zone == zone) {
    final time = there(now);
    final isAhead = plan.hour * 60 + plan.minute > time.hour * 60 + time.minute;
    if (dayOf(nextAt) == today) return false;
    if (isAhead && (daysOf(plan)?.contains(today.weekday) ?? false)) return true;
  }
  final last = routine.lastRun;
  if (routine.openRun == null && (last == null || endsBefore(last))) return false;
  final hasAll = history != null && history.isRead && (!history.hasOlder || runs.any(endsBefore));
  return hasAll && runs.every((run) => whenOf(run) != null && run.cause is RunCauseKnown) ? false : null;
}

/// The next time of a schedule that was not saved, by this device's clock. [ranToday]: it began today already, and
/// begins once a day.
DateTime? nextOf(
  Set<int> days,
  int hour,
  int minute, {
  required int ahead,
  required DateTime now,
  bool ranToday = false,
}) {
  final there = now.toLocal().subtract(Duration(minutes: ahead));
  for (var day = 0; day <= 7; day++) {
    final at = DateTime(there.year, there.month, there.day + day, hour, minute);
    if (!days.contains(at.weekday) || !at.isAfter(there) || day == 0 && ranToday) continue;
    return at.add(Duration(minutes: ahead));
  }
  return null;
}

/// The sign before a run.
enum RunSign {
  ok(Pic.check),
  late(Pic.clock),
  missed(Pic.minus),
  failed(Pic.alert),
  partly(Pic.talk),
  waits(Pic.clock),

  /// At work: a dot in the bot's colour.
  running(null),

  /// Nothing is known of how it went.
  unknown(null);

  const RunSign(this.pic);
  final Pic? pic;
}

/// A line of the last times. [opens]: the conversation it ran in.
typedef RunLine = ({RoutineRunId id, RunSign sign, String when, String? says, ChannelId? opens});

/// The last times, the newest first. Those that did not happen, one after the other and for one reason, are one line.
List<RunLine> linesOf(ClientState state, List<RoutineRun> runs, DateTime now) {
  final lines = <RunLine>[];
  final newest = runs.reversed.toList();
  for (var i = 0; i < newest.length; i++) {
    final run = newest[i];
    final same = [run];
    while (i + 1 < newest.length && _isSameMiss(run, newest[i + 1])) {
      same.add(newest[++i]);
    }
    lines.add(same.length == 1 ? _lineOf(state, run, now) : _missedLine(state, same, now));
  }
  return lines;
}

String _nameIn(ClientState state, BotId id) => isolate(writerIn(state, id)?.name ?? t.conversation.unknownBot);

String? _reason(RunObstacle why, String name) => switch (routineWords.why(why, name)) {
  '' => null,
  final says => says,
};

/// Why a run began late, or null when it is not known.
String? lateReason(RunObstacle why, String name) =>
    why == RunObstacleKnown.botBusy ? routineWords.lateBusy(name) : _reason(why, name);

bool _isSameMiss(RoutineRun a, RoutineRun b) => switch ((a.progress, b.progress)) {
  (MissedRun(why: final RunObstacleKnown one), MissedRun(why: final other)) =>
    one == other && a.botId == b.botId && clockTime(a.dueAt) == clockTime(b.dueAt),
  _ => false,
};

/// So many days are named.
const _named = 3;

RunLine _missedLine(ClientState state, List<RoutineRun> runs, DateTime now) {
  final why = (runs.first.progress as MissedRun).why;
  return (
    id: runs.first.runId,
    sign: RunSign.missed,
    when: runs.length > _named
        ? routineWords.many(runs.length, runDay(runs.last.dueAt, now))
        : routineWords.several([for (final run in runs) runDay(run.dueAt, now)], clockTime(runs.first.dueAt)),
    says: routineWords.missed(_reason(why, _nameIn(state, runs.first.botId))),
    opens: null,
  );
}

RunLine _lineOf(ClientState state, RoutineRun run, DateTime now) {
  const w = routineWords;
  final name = _nameIn(state, run.botId);
  final byOwner = run.cause == RunCauseKnown.owner;
  String at(Timestamp time) => '${capital(runDay(time, now))}, ${clockTime(time)}';
  switch (run.progress) {
    case MissedRun(:final why):
      return (
        id: run.runId,
        sign: RunSign.missed,
        when: at(run.dueAt),
        says: w.missed(_reason(why, name)),
        opens: null,
      );
    case RunProgressWaiting():
      return (
        id: run.runId,
        sign: RunSign.waits,
        when: at(run.dueAt),
        says: byOwner ? '${w.waitsTurn}, ${w.byYouToo}' : w.waitsTurn,
        opens: null,
      );
    case final RunWork work:
      final (sign, says) = _workSays(state, run, work, name, now, byOwner: byOwner);
      return (
        id: run.runId,
        sign: sign,
        when: at(work.startedAt),
        says: says,
        opens: talkIn(state, work.channelId) == null ? null : work.channelId,
      );
    case RunProgressUnknown():
      return (id: run.runId, sign: RunSign.unknown, when: at(run.dueAt), says: null, opens: null);
  }
}

(RunSign, String) _workSays(
  ClientState state,
  RoutineRun run,
  RunWork work,
  String name,
  DateTime now, {
  required bool byOwner,
}) {
  const w = routineWords;
  if (isRunOpen(run)) {
    final says = work.state is TaskStateRunning ? w.running : openSays(run, name);
    return (
      work.state is TaskStateRunning
          ? RunSign.running
          : runAwaitsOwner(run)
          ? RunSign.partly
          : RunSign.waits,
      byOwner ? '$says, ${w.byYouToo}' : says,
    );
  }
  // One line of the bot's own words, and never the app's.
  final words = switch (work.result) {
    final result? when !isBlank(result) => '“${isolate(displayName(result))}”',
    _ => null,
  };
  final steps = work.steps;
  final left = steps != null && steps.done < steps.total ? w.stoppedAt(steps.done + 1, steps.total) : null;
  final late = work.lateWhy == null
      ? null
      : w.late(dueSays(run.dueAt, work.startedAt, now), lateReason(work.lateWhy!, name));
  final (sign, says) = switch (work.outcome) {
    TaskOutcomeDone() when left != null => (RunSign.partly, left),
    TaskOutcomeDone() => (late == null ? RunSign.ok : RunSign.late, null),
    FailedTask() => (RunSign.failed, w.failed(words)),
    TaskOutcomeCancelled() => (RunSign.missed, w.cancelled),
    _ => (RunSign.unknown, w.endedUnknown),
  };
  if (late != null) return (sign, says == null ? late : '$late $says');
  final channel = channelCalled(state, work.channelId);
  return (
    sign,
    [
      if (byOwner) w.byYou,
      if (says != null) says else ?words ?? (byOwner ? null : (channel == null ? w.doneInTalk : w.doneIn(channel))),
      if (work.workedSeconds case final seconds? when says == null) workedSays(seconds),
    ].join(' · '),
  );
}
