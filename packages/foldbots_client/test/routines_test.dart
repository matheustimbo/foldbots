// The routines of the bots: what is held of them, what is read, and what the owner does.
import 'dart:convert';

import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/src/reduce.dart' show disconnected, settled;
import 'package:foldbots_client/testing.dart';
import 'package:test/test.dart';

import 'support/sequences.dart';

const _id = RoutineId('manha');

ClientState _state({
  List<Routine> routines = const [],
  Set<AbilityKnown>? abilities,
}) => aState(
  bots: [aBot('nilo'), aBot('vega')],
  channels: [
    aChannel('talk-nilo', bots: ['nilo']),
    aChannel('talk-vega', bots: ['vega']),
    aChannel('entrega', name: 'entrega', bots: ['nilo', 'vega']),
  ],
  routines: routines,
  abilities: abilities,
);

/// A client that read the state, and no routine yet.
FakeClient _unread({Set<AbilityKnown>? abilities}) => FakeClient(
  _state(abilities: abilities).copyWith(routines: const HeldRoutines()),
);

Routine _routine(
  String id, {
  RoutineState state = const RoutineStateActive(),
  int revision = 1,
  RoutineRun? last,
  RoutineRun? open,
  String name = 'Morning',
  List<RoutineNotice> notices = const [],
}) => aRoutine(
  id,
  bot: 'nilo',
  channel: 'talk-nilo',
  name: name,
  state: state,
  revision: revision,
  lastRun: last,
  openRun: open,
  notices: notices,
);

RoutineRun _run(
  String id, {
  int at = 0,
  String of = 'manha',
  RunProgress progress = const MissedRun(why: RunObstacleKnown.computerOff),
  RunCause cause = RunCauseKnown.schedule,
}) => RoutineRun(
  runId: RoutineRunId(id),
  routineId: RoutineId(of),
  botId: const BotId('nilo'),
  dueAt: sampleTime(at),
  cause: cause,
  progress: progress,
);

const _waits = RunProgressWaiting();

RoutineNotice _notice(String id, {String by = 'client-other'}) => RoutineNotice(
  noticeId: RoutineNoticeId(id),
  clientId: ClientId(by),
  deviceName: 'Notebook',
  what: RoutineWritingKnown.created,
  at: sampleAt,
);

RoutinesRead _page(List<Routine> routines, {bool hasOlder = false}) =>
    RoutinesRead(
      position: BigInt.zero,
      routines: routines,
      hasOlder: hasOlder,
      zone: const ZoneName('America/Sao_Paulo'),
    );

RoutineRunsRead _runs(List<RoutineRun> runs, {bool hasOlder = false}) =>
    RoutineRunsRead(
      position: BigInt.zero,
      routineId: _id,
      runs: runs,
      hasOlder: hasOlder,
    );

List<String> _ids(Iterable<Routine> routines) => [
  for (final routine in routines) routine.routineId.value,
];
List<String> _runIds(Iterable<RoutineRun> runs) => [
  for (final run in runs) run.runId.value,
];

extension on FakeClient {
  Routine get held => state.routines[_id]!;
  List<String> get names => _ids(state.routines.list.routines);

  /// Makes the client ask for what it lacks.
  void ask() => showRoutineRuns(_id)();

  /// Gives the state again, as after a connection that was lost.
  void readAgain() {
    put(state.copyWith(owed: const Owed(state: true)));
    ask();
    reply(
      idOf<CommandReadState>(),
      StateRead(
        position: state.position!,
        space: state.space!,
        owner: state.owner!,
        bots: state.bots,
        channels: state.channels,
        requests: const [],
        away: null,
        abilities: AbilityKnown.values,
      ),
    );
  }

  /// The connection is lost, and the service answers again.
  void loseAnswer() => put(disconnected(state));
}

void main() {
  group('what is held', () {
    test('every recorded routine is held as it is', () {
      final recorded = frames(8, 'evt_routine_changed');
      expect(recorded, isNotEmpty);
      for (final MapEntry(key: name, value: text) in recorded.entries) {
        final client = _unread();
        final event =
            (ServiceFrame.fromText(text) as EventEnvelope).event
                as RoutineChanged;
        client.event(event);
        expect(
          jsonEncode(client.state.routines[event.routine.routineId]?.toJson()),
          jsonEncode(event.routine.toJson()),
          reason: name,
        );
        expect(client.state.owed.state, isFalse, reason: name);
      }
    });

    test('every page is read, and they stand in the order of their making', () {
      final client = _unread()..ask();
      expect(client.commandsOf<ReadRoutines>(), hasLength(1));
      client.reply(
        client.idOf<ReadRoutines>(),
        _page([_routine('c'), _routine('d')], hasOlder: true),
      );
      expect(client.state.routines.list.isRead, isFalse);
      expect(
        client.commandsOf<ReadRoutines>().last.before,
        const RoutineId('c'),
      );
      client.event(RoutineChanged(routine: _routine('e')));
      client.reply(
        client.idOf<ReadRoutines>(),
        _page([_routine('a'), _routine('b')]),
      );
      expect(client.names, ['a', 'b', 'c', 'd', 'e']);
      expect(client.state.routines.list.isRead, isTrue);
      expect(client.state.routines.zone, const ZoneName('America/Sao_Paulo'));
      expect(client.commandsOf<ReadRoutines>(), hasLength(2));
    });

    test('a page after a routine that was removed begins again', () {
      final client = _unread()..ask();
      client.reply(
        client.idOf<ReadRoutines>(),
        _page([_routine('c')], hasOlder: true),
      );
      client
        ..event(const RoutineRemoved(routineId: RoutineId('c')))
        ..reject(
          client.idOf<ReadRoutines>(),
          CommandRejectionKnown.routineNotFound,
        );
      expect(client.commandsOf<ReadRoutines>(), hasLength(3));
      expect(client.commandsOf<ReadRoutines>().last.before, isNull);
    });

    test('a refused page is asked for again only by the owner', () {
      final client = _unread()..ask();
      client.reject(client.idOf<ReadRoutines>(), CommandRejectionKnown.invalid);
      expect(
        client.state.routines.list.refusal,
        const Rejected(CommandRejectionKnown.invalid),
      );
      client.ask();
      expect(client.commandsOf<ReadRoutines>(), hasLength(1));
      client.readRoutinesAgain();
      expect(client.commandsOf<ReadRoutines>(), hasLength(2));
    });

    test('a new state keeps them in sight until they are read again', () {
      final client = FakeClient(
        _state(routines: [_routine('manha'), _routine('noite')]),
      )..readAgain();
      expect(client.names, ['manha', 'noite']);
      expect(client.state.routines.list.isRead, isFalse);
      client.reply(client.idOf<ReadRoutines>(), _page([_routine('manha')]));
      expect(client.names, ['manha']);
      expect(client.state.routines.list.isRead, isTrue);
    });

    test('a page asked for before a state is dropped', () {
      final client = _unread()..ask();
      final before = client.idOf<ReadRoutines>();
      client
        ..readAgain()
        ..reply(before, _page([_routine('old')]));
      expect(client.names, isEmpty);
    });
  });

  group('the runs of a routine', () {
    test('one that changed takes its own place', () {
      final client = FakeClient(
        _state(
          routines: [_routine('manha', last: _run('1', progress: _waits))],
        ),
      );
      client.event(RoutineRunChanged(run: _run('1')));
      expect(client.held.lastRun?.progress, isA<MissedRun>());
      expect(openRunOf(client.held), isNull);
    });

    test('one due later passes over the open one, which is not lost', () {
      final client = FakeClient(
        _state(
          routines: [_routine('manha', last: _run('1', progress: _waits))],
        ),
      );
      client.event(RoutineRunChanged(run: _run('2', at: 60)));
      expect(client.held.lastRun?.runId, const RoutineRunId('2'));
      expect(openRunOf(client.held)?.runId, const RoutineRunId('1'));
      client.event(RoutineRunChanged(run: _run('1')));
      expect(client.held.openRun, isNull);
      expect(client.held.lastRun?.runId, const RoutineRunId('2'));
    });

    test('an older one, or one of a routine not held, changes nothing', () {
      final client = FakeClient(
        _state(routines: [_routine('manha', last: _run('5', at: 60))]),
      );
      final held = client.held;
      client
        ..event(RoutineRunChanged(run: _run('4')))
        ..event(RoutineRunChanged(run: _run('9', at: 90, of: 'other')));
      expect(client.held, same(held));
      expect(client.names, ['manha']);
      expect(client.state.owed.state, isFalse);
    });

    test('one of a progress this build does not know is open', () {
      for (final text in frames(
        8,
        'evt_routine_changed_unknown_values',
      ).values) {
        final event =
            (ServiceFrame.fromText(text) as EventEnvelope).event
                as RoutineChanged;
        final last = event.routine.lastRun;
        if (last?.progress is RunProgressUnknown) {
          expect(isRunOpen(last!), isTrue);
        }
      }
      expect(isRunOpen(_run('1', progress: _waits)), isTrue);
      expect(isRunOpen(_run('1')), isFalse);
    });

    test('are read a page at a time, and events join them by their time', () {
      final client = FakeClient(_state(routines: [_routine('manha')]));
      addTearDown(client.showRoutineRuns(_id));
      client.reply(
        client.idOf<ReadRoutineRuns>(),
        _runs([_run('3', at: 30), _run('4', at: 40)], hasOlder: true),
      );
      client
        ..event(RoutineRunChanged(run: _run('5', at: 50)))
        ..event(RoutineRunChanged(run: _run('1', at: 10)));
      List<String> held() => _runIds(client.state.routines.runs[_id]!.runs);
      expect(held(), ['3', '4', '5'], reason: 'an older one has its own page');
      client.readOlderRuns(_id);
      expect(
        client.commandsOf<ReadRoutineRuns>().last.before,
        const RoutineRunId('3'),
      );
      client.reply(
        client.idOf<ReadRoutineRuns>(),
        _runs([_run('1', at: 10), _run('2', at: 20)]),
      );
      expect(held(), ['1', '2', '3', '4', '5']);
      client.readOlderRuns(_id);
      expect(client.commandsOf<ReadRoutineRuns>(), hasLength(2));
    });

    test('are read again after a new state', () {
      final client = FakeClient(_state(routines: [_routine('manha')]));
      addTearDown(client.showRoutineRuns(_id));
      client
        ..reply(client.idOf<ReadRoutineRuns>(), _runs([_run('1')]))
        ..readAgain();
      expect(client.commandsOf<ReadRoutineRuns>(), hasLength(2));
      expect(client.commandsOf<ReadRoutineRuns>().last.before, isNull);
      expect(_runIds(client.state.routines.runs[_id]!.runs), ['1']);
      client.reply(client.idOf<ReadRoutineRuns>(), _runs([_run('2', at: 9)]));
      expect(_runIds(client.state.routines.runs[_id]!.runs), ['2']);
    });

    test('go with the routine', () {
      final client = FakeClient(_state(routines: [_routine('manha')]));
      addTearDown(client.showRoutineRuns(_id));
      client
        ..reply(client.idOf<ReadRoutineRuns>(), _runs([_run('1')]))
        ..event(const RoutineRemoved(routineId: _id));
      expect(client.state.routines[_id], isNull);
      expect(client.state.routines.runs, isEmpty);
    });
  });

  group('what the owner does', () {
    ActStatus? came(FakeClient client, [RoutineId? id = _id]) =>
        client.state.routines.acts[id]?.status;

    test('one that is made waits for a connection, and says its id', () {
      final client = FakeClient(_state())..loseAnswer();
      expect(client.createRoutine(_routine('x').plan), isTrue);
      expect(client.createRoutine(_routine('x').plan), isFalse);
      client.loseAnswer();
      expect(came(client, null), isA<Sending>());
      final id = client.idOf<CreateRoutine>();
      client
        ..put(client.state.copyWith(status: ConnectionStatus.live))
        ..reply(id, const RoutineCreated(routineId: RoutineId('new')));
      expect(came(client, null), isA<Accepted>());
      expect(client.state.routines.acts[null]?.made, const RoutineId('new'));
      client.heardRoutineAct(null);
      expect(client.state.routines.acts, isEmpty);
    });

    test('one act at a time, and what came of it stays until it is heard', () {
      final client = FakeClient(_state(routines: [_routine('manha')]));
      expect(client.pauseRoutine(_id), isTrue);
      expect(client.removeRoutine(_id), isFalse);
      client.heardRoutineAct(_id);
      expect(came(client), isA<Sending>());
      client.accept(client.idOf<PauseRoutine>());
      expect(came(client), isA<Accepted>());
      expect(client.resumeRoutine(_id), isTrue);
      client.reject(
        client.idOf<ResumeRoutine>(),
        CommandRejectionKnown.botNotInChannel,
      );
      expect(
        came(client),
        const Failed(Rejected(CommandRejectionKnown.botNotInChannel)),
      );
    });

    test('never runs one over an open run', () {
      final client = FakeClient(
        _state(
          routines: [
            _routine(
              'manha',
              last: _run('2', at: 9),
              open: _run('1', progress: _waits),
            ),
          ],
        ),
      );
      expect(client.runRoutine(_id), isFalse);
      client.event(RoutineRunChanged(run: _run('1')));
      expect(client.runRoutine(_id), isTrue);
    });

    test('nothing but a new one waits for a connection', () {
      final client = FakeClient(_state(routines: [_routine('manha')]))
        ..loseAnswer();
      expect(client.runRoutine(_id), isTrue);
      expect(came(client), const Failed(Unheard.noAnswer));
      expect(client.commandsOf<RunRoutine>(), isEmpty);
    });

    test('one that is not there any more is not held', () {
      final client = FakeClient(_state(routines: [_routine('manha')]))
        ..pauseRoutine(_id);
      client.reject(
        client.idOf<PauseRoutine>(),
        CommandRejectionKnown.routineNotFound,
      );
      expect(client.names, isEmpty);
      expect(
        came(client),
        const Failed(Rejected(CommandRejectionKnown.routineNotFound)),
      );
    });

    test('a removal of one that is gone was done', () {
      final client = FakeClient(_state(routines: [_routine('manha')]))
        ..removeRoutine(_id);
      client.reject(
        client.idOf<RemoveRoutine>(),
        CommandRejectionKnown.routineNotFound,
      );
      expect(client.names, isEmpty);
      expect(came(client), isA<Accepted>());
    });

    group('with its answer lost, the routine says what came of it:', () {
      ActStatus? after(
        void Function(FakeClient client) act, {
        required Routine? now,
        int clock = 0,
      }) {
        final client = FakeClient(
          _state(routines: [_routine('manha', last: _run('1'))]),
        );
        act(client);
        client.loseAnswer();
        expect(came(client), isA<Unsure>());
        final read = readRoutines([?now]);
        return settled(
          client.state.copyWith(
            status: ConnectionStatus.live,
            routines: read.copyWith(acts: client.state.routines.acts),
          ),
          clock,
        ).routines.acts[_id]?.status;
      }

      const late = 1 << 40;
      const paused = RoutinePause(why: PauseReasonKnown.owner);

      test('a pause', () {
        void act(FakeClient c) => c.pauseRoutine(_id);
        expect(
          after(act, now: _routine('manha', state: paused)),
          isA<Accepted>(),
        );
        expect(after(act, now: _routine('manha')), isA<Unsure>());
        expect(
          after(act, now: _routine('manha'), clock: late),
          const Failed(Unheard.noAnswer),
        );
      });

      test('a run', () {
        void act(FakeClient c) => c.runRoutine(_id);
        final asked = _run('2', at: 5, cause: RunCauseKnown.owner);
        expect(
          after(act, now: _routine('manha', last: asked)),
          isA<Accepted>(),
        );
        expect(
          after(act, now: _routine('manha', last: _run('1'))),
          isA<Unsure>(),
        );
      });

      test('a removal', () {
        void act(FakeClient c) => c.removeRoutine(_id);
        expect(after(act, now: null), isA<Accepted>());
        expect(after(act, now: _routine('manha')), isA<Unsure>());
      });

      test('a change', () {
        final plan = _routine('manha', name: 'Mine').plan;
        void act(FakeClient c) => c.changeRoutine(_id, 1, plan);
        expect(
          after(act, now: _routine('manha', name: 'Mine', revision: 2)),
          isA<Accepted>(),
        );
        expect(
          after(act, now: _routine('manha', name: 'Theirs', revision: 2)),
          const Failed(Rejected(CommandRejectionKnown.routineChangedMeanwhile)),
        );
        expect(after(act, now: _routine('manha')), isA<Unsure>());
      });
    });
  });

  group('a notice', () {
    List<RoutineWrittenNotice> told(FakeClient client) =>
        client.slices.notices.value.whereType<RoutineWrittenNotice>().toList();

    test('of another device is told until it is dismissed', () {
      final client = FakeClient(
        _state(
          routines: [
            _routine('manha', notices: [_notice('n1')]),
          ],
        ),
      );
      expect(told(client).single.notice.noticeId.value, 'n1');
      client.dismissRoutineNotice(_id, const RoutineNoticeId('n1'));
      expect(told(client), isEmpty);
      expect(client.commandsOf<DismissRoutineNotice>(), hasLength(1));
      client.reject(
        client.idOf<DismissRoutineNotice>(),
        CommandRejectionKnown.busy,
      );
    });

    test('of this device is not', () {
      final client = FakeClient(
        _state(
          routines: [
            _routine('manha', notices: [_notice('n1', by: 'client-this')]),
          ],
        ),
      );
      expect(told(client), isEmpty);
    });
  });

  test('a service that does not offer them is asked nothing', () {
    final client = _unread(
      abilities: {...AbilityKnown.values}..remove(AbilityKnown.routines),
    );
    addTearDown(client.showRoutineRuns(_id));
    client.event(RoutineChanged(routine: _routine('manha')));
    expect(client.names, isEmpty);
    expect(client.slices.offersRoutines.value, isFalse);
    expect(client.createRoutine(_routine('x').plan), isFalse);
    expect(client.commands, isEmpty);
  });
}
