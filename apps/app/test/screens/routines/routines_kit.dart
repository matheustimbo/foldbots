import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../../kit.dart';

/// A space with the routines of the drawing: one of each state that the owner can meet.

const workdays = [
  WeekdayKnown.monday,
  WeekdayKnown.tuesday,
  WeekdayKnown.wednesday,
  WeekdayKnown.thursday,
  WeekdayKnown.friday,
];
const brasilia = ZoneName('America/Sao_Paulo');

WeeklySchedule weekly(List<Weekday> days, int hour, {int minute = 0, ZoneName zone = brasilia}) =>
    WeeklySchedule(days: days, hour: hour, minute: minute, zone: zone);

/// A time of this device's clock, [days] after the day of [now].
Timestamp dayAt(int days, int hour, {int minute = 0, DateTime? now}) {
  final today = (now ?? noon).toLocal();
  final at = DateTime(today.year, today.month, today.day + days, hour, minute).toUtc();
  return Timestamp('${at.toIso8601String().split('.').first}Z');
}

RoutineRun runOf(
  String id,
  String routine,
  String bot,
  Timestamp dueAt,
  RunProgress progress, {
  RunCause cause = RunCauseKnown.schedule,
}) => RoutineRun(
  runId: RoutineRunId(id),
  routineId: RoutineId(routine),
  botId: botNamed(bot),
  dueAt: dueAt,
  cause: cause,
  progress: progress,
);

RunWork work(
  String bot,
  Timestamp startedAt, {
  TaskState? state,
  TaskOutcome? outcome,
  RunObstacle? late,
  int? seconds = 180,
  RunSteps? steps,
  String? result,
  ChannelId? channel,
}) => RunWork(
  taskId: TaskId('task-${startedAt.value}'),
  channelId: channel ?? talkWith(bot),
  messageId: MessageId('run-${startedAt.value}'),
  startedAt: startedAt,
  lateWhy: late,
  state: state ?? const TaskStateFinished(),
  outcome: state == null ? outcome ?? const TaskOutcomeDone() : null,
  workedSeconds: state == null ? seconds : null,
  steps: steps,
  result: result,
);

RunWork asking(String bot, Timestamp at) =>
    work(bot, at, state: const Suspension(reason: SuspendReasonKnown.awaitingAuthorization));

Routine planned(
  String id,
  String bot,
  String name,
  String text,
  RoutineSchedule schedule, {
  RoutineState state = const RoutineStateActive(),
  ChannelId? channel,
  Timestamp? nextAt,
  RoutineRun? lastRun,
  RoutineRun? openRun,
  int revision = 1,
}) => aRoutine(
  id,
  bot: botNamed(bot).value,
  channel: (channel ?? talkWith(bot)).value,
  name: name,
  text: text,
  schedule: schedule,
  state: state,
  nextAt: nextAt,
  lastRun: lastRun,
  openRun: openRun,
  revision: revision,
);

const paused = RoutinePause(why: PauseReasonKnown.owner);
const failed = RoutinePause(why: PauseReasonKnown.failures);

/// The times of the first routine: late, two that did not happen, and two that did.
List<RoutineRun> morningRuns({DateTime? now}) {
  Timestamp at(int days, int hour, [int minute = 0]) => dayAt(days, hour, minute: minute, now: now);
  RoutineRun run(int days, RunProgress progress) => runOf('manha$days', 'manha', 'Nilo', at(days, 8), progress);
  return [
    run(-8, work('Nilo', at(-8, 8), seconds: 240)),
    run(-3, work('Nilo', at(-3, 8), result: 'Nada parado.')),
    run(-2, const MissedRun(why: RunObstacleKnown.computerOff)),
    run(-1, const MissedRun(why: RunObstacleKnown.computerOff)),
    run(0, work('Nilo', at(0, 8, 32), late: RunObstacleKnown.computerOff)),
  ];
}

/// One of each way a time can go.
List<RoutineRun> suiteRuns({DateTime? now}) {
  Timestamp at(int days) => dayAt(days, 7, now: now);
  RoutineRun run(int days, RunProgress progress) => runOf('suite$days', 'suite', 'Vega', at(days), progress);
  return [
    run(
      -9,
      work(
        'Vega',
        at(-9),
        outcome: const FailedTask(why: TaskFailureKnown.botFailed),
        result: 'passou de 1 hora.',
      ),
    ),
    run(-8, const MissedRun(why: RunObstacleKnown.spaceFull)),
    run(-7, const MissedRun(why: RunObstacleKnown.botBusy)),
    run(-6, const MissedRun(why: RunObstacleKnown.usageLimit)),
    run(-5, const MissedRun(why: RunObstacleKnown.botPaused)),
    run(-4, work('Vega', at(-4), steps: const RunSteps(done: 2, total: 4))),
    run(-3, const MissedRun(why: RunObstacleKnown.lastRunAwaitsOwner)),
    run(-1, work('Vega', at(-1), seconds: 660, result: 'Todos passaram')),
  ];
}

const entrega = ChannelId('entrega');

/// Those of the drawing, as of [now].
List<Routine> drawnRoutines({DateTime? now}) => [
  planned(
    'manha',
    'Nilo',
    'Resumo da manhã',
    'Resuma o que mudou no projeto desde ontem e diga o que está parado.',
    weekly(workdays, 8),
    nextAt: dayAt(2, 8, now: now),
    lastRun: morningRuns(now: now).last,
  ),
  planned(
    'suite',
    'Vega',
    'Rodar a suíte web',
    'Rode a suíte web inteira e conte o que falhou.',
    weekly(workdays, 18),
    nextAt: dayAt(1, 18, now: now),
    lastRun: suiteRuns(now: now).last,
  ),
  planned(
    'semana',
    'Íris',
    'Pendências da semana',
    'Liste o que ficou sem revisão e quem espera resposta.',
    weekly([WeekdayKnown.monday], 9),
    channel: entrega,
    nextAt: dayAt(2, 9, now: now),
  ),
  planned(
    'catalogo',
    'Lola',
    'Conferir o catálogo',
    'Confira se algum item do catálogo está sem nome ou sem preço.',
    weekly(WeekdayKnown.values, 9),
    state: failed,
  ),
  planned(
    'agenda',
    'Tomé',
    'Preparar a agenda',
    'Monte a agenda de amanhã com o que ficou combinado hoje.',
    weekly(workdays, 17, minute: 30),
    state: paused,
  ),
];

/// The space, with [routines] read. [offered]: the service has routines.
ClientState withRoutines(
  List<Routine> routines, {
  bool offered = true,
  Map<String, List<RoutineRun>> runs = const {},
  List<Bot>? bots,
}) {
  final state = space(
    bots ??
        [
          bot('Nilo', job: 'API', color: BotColorKnown.pitanga),
          bot('Vega', job: 'Testes', color: BotColorKnown.sun),
          bot('Íris', job: 'Revisão', color: BotColorKnown.iris),
          bot('Lola', job: 'Dados', color: BotColorKnown.leaf),
          bot('Tomé', job: 'Agenda', color: BotColorKnown.grape),
        ],
    channels: [
      if (bots == null) channel('entrega', 'entrega', ['Nilo', 'Vega', 'Íris']),
    ],
  );
  return state.copyWith(
    abilities: offered
        ? {...state.abilities, AbilityKnown.routines}
        : ({...state.abilities}..remove(AbilityKnown.routines)),
    routines: offered ? readRoutines(routines, runs: runs) : const HeldRoutines(),
  );
}
