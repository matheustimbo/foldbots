// The tasks of the bots: what is held of them, what is read, and what the owner does.
import 'dart:convert';

import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/src/reduce.dart' show disconnected, settled;
import 'package:foldbots_client/testing.dart';
import 'package:test/test.dart';

import 'support/sequences.dart';

const _pipa = BotId('pipa');
const _talk = ChannelId('talk-pipa');
const _done = TaskOutcomeDone();

ClientState _state({
  List<Task> tasks = const [],
  List<Message> messages = const [],
  Set<AbilityKnown>? abilities,
}) => aState(
  bots: [aBot('pipa'), aBot('nilo')],
  channels: [
    aChannel('talk-pipa', bots: ['pipa']),
    aChannel('talk-nilo', bots: ['nilo']),
    aChannel('site', name: 'site', bots: ['pipa', 'nilo']),
  ],
  messages: messages,
  tasks: tasks,
  abilities: abilities,
);

/// A client that read the state, and no task yet.
FakeClient _unread({
  List<Message> messages = const [],
  Set<AbilityKnown>? abilities,
}) => FakeClient(
  _state(
    messages: messages,
    abilities: abilities,
  ).copyWith(tasks: const HeldTasks()),
);

Task _open(String id, {int at = 0, String bot = 'pipa', TaskState? state}) =>
    aTask(
      id,
      bot: bot,
      channel: 'talk-$bot',
      createdAt: sampleTime(at),
      state: state ?? const TaskStateRunning(),
    );

Task _ended(
  String id, {
  required int at,
  String bot = 'pipa',
  String? channel,
  TaskOutcome outcome = _done,
}) => aTask(
  id,
  bot: bot,
  channel: channel ?? 'talk-$bot',
  since: sampleTime(at),
  outcome: outcome,
);

TasksRead _page(List<Task> tasks, {bool hasOlder = false}) =>
    TasksRead(position: BigInt.zero, tasks: tasks, hasOlder: hasOlder);

/// The ids of the tasks.
List<String> _ids(Iterable<Task> tasks) => [
  for (final task in tasks) task.taskId.value,
];

extension on FakeClient {
  /// Gives the state again, as after a connection that was lost.
  void readAgain({Set<AbilityKnown>? abilities}) {
    put(state.copyWith(owed: const Owed(state: true)));
    markRead(_talk, const MessageId('none'));
    showTask(const TaskId('any'))();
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
        abilities: [...abilities ?? AbilityKnown.values],
      ),
    );
  }

  void answerTasks(ReadTasks read, TasksRead page) => reply(
    sentCommands.lastWhere((e) => identical(e.command, read)).commandId,
    page,
  );
}

void main() {
  test(
    'every recorded task is held, and an event replaces the whole of it',
    () {
      final client = _unread();
      for (final MapEntry(key: name, value: text) in {
        ...frames(7, 'evt_task_changed'),
      }.entries) {
        final event =
            (ServiceFrame.fromText(text) as EventEnvelope).event as TaskChanged;
        client.event(event);
        final held = client.slices.task(event.task.taskId).value.task;
        expect(
          jsonEncode(held?.toJson()),
          jsonEncode(event.task.toJson()),
          reason: name,
        );
        expect(client.state.owed.state, isFalse, reason: name);
      }
      expect(client.state.tasks.byId, hasLength(lessThan(4)));
    },
  );

  test('every recorded answer is held', () {
    final pages = frames(7, 'rpl_tasks_read');
    expect(pages, isNotEmpty);
    for (final MapEntry(key: name, value: text) in pages.entries) {
      final page =
          (ServiceFrame.fromText(text) as ReplyEnvelope).reply as TasksRead;
      final client = _unread()..showOpenTasks();
      client.reply(client.idOf<ReadTasks>(), page);
      expect(client.state.tasks.byId.keys, {
        for (final task in page.tasks) task.taskId,
      }, reason: name);
    }
    for (final MapEntry(key: name, value: text) in frames(
      7,
      'rpl_task_read',
    ).entries) {
      final read =
          (ServiceFrame.fromText(text) as ReplyEnvelope).reply as TaskRead;
      final id = read.task.taskId;
      final client = _unread()..showTask(id);
      client.reply(client.idOf<ReadTask>(), read);
      expect(client.slices.task(id).value.request, read.request, reason: name);
    }
  });

  test('a service that does not offer tasks is asked for none, and none of '
      'them is held', () {
    final client = _unread(
      abilities: {...AbilityKnown.values}..remove(AbilityKnown.tasks),
      messages: [aMessage('m1', channel: 'talk-pipa')],
    );
    client
      ..show(_talk)
      ..showOpenTasks()
      ..showEndedTasks()
      ..showTask(const TaskId('t1'))
      ..event(TaskChanged(task: _open('t1')))
      ..cancelTask(const TaskId('t1'))
      ..readOlderTasks();
    expect(client.commands, isEmpty);
    expect(client.state.tasks.byId, isEmpty);
    expect(client.slices.offersTasks.value, isFalse);
  });

  test('those that did not end are all read, page by page, in the order they '
      'were asked for', () {
    final client = _unread()..showOpenTasks();
    final first = client.commandsOf<ReadTasks>().single;
    expect((first.ended, first.botId, first.before), (false, null, null));
    client.answerTasks(
      first,
      _page([_open('t2', at: 2), _open('t3', at: 3)], hasOlder: true),
    );
    expect(client.slices.openTasks.value.isRead, isFalse);
    final second = client.commandsOf<ReadTasks>().last;
    expect(second.before, const TaskId('t2'));
    client.answerTasks(second, _page([_open('t1', at: 1)]));
    final list = client.slices.openTasks.value;
    expect(_ids(list.tasks), ['t1', 't2', 't3']);
    expect(list.isRead, isTrue);
    expect(client.commandsOf<ReadTasks>(), hasLength(2));
  });

  test('a task that ends goes from one list to the other', () {
    final client = FakeClient(
      _state(tasks: [_open('t1'), _ended('t0', at: 5)]),
    );
    client.event(TaskChanged(task: _ended('t1', at: 9)));
    expect(client.slices.openTasks.value.tasks, isEmpty);
    expect(_ids(client.slices.endedTasks().value.tasks), ['t1', 't0']);
    expect(client.slices.tasksIn(_talk).value, isEmpty);
  });

  test('older ended tasks are read when the owner asks, of all or of one '
      'bot', () {
    final client = _unread()..showEndedTasks(of: _pipa);
    ReadTasks last() => client.commandsOf<ReadTasks>().last;
    expect((last().ended, last().botId), (true, _pipa));
    client.answerTasks(last(), _page([_ended('t9', at: 9)], hasOlder: true));
    client
      ..readOlderTasks(of: _pipa)
      ..readOlderTasks(of: _pipa);
    expect(client.commandsOf<ReadTasks>(), hasLength(2));
    expect(last().before, const TaskId('t9'));
    client.answerTasks(last(), _page([_ended('t8', at: 8)]));
    final list = client.slices.endedTasks(_pipa).value;
    expect(_ids(list.tasks), ['t9', 't8']);
    expect(list.hasOlder, isFalse);
    client.readOlderTasks(of: _pipa);
    expect(client.commandsOf<ReadTasks>(), hasLength(2));
  });

  test('a list has no hole: a task older than its pages, that another list '
      'brought, waits for them', () {
    final client = _unread()
      ..showEndedTasks()
      ..showEndedTasks(of: _pipa);
    final [_, all, own] = [
      const ReadTasks(ended: false),
      ...client.commandsOf<ReadTasks>().where((c) => c.ended),
    ];
    client
      ..answerTasks(
        all,
        _page([_ended('n9', at: 9, bot: 'nilo')], hasOlder: true),
      )
      ..answerTasks(own, _page([_ended('p1', at: 1)]));
    expect(_ids(client.slices.endedTasks().value.tasks), ['n9']);
    expect(_ids(client.slices.endedTasks(_pipa).value.tasks), ['p1']);
  });

  group('after the state is read again', () {
    test('a list shows what it had until it is read, and then only what '
        'there is', () {
      final client = FakeClient(_state(tasks: [_open('t1'), _open('t2')]))
        ..showOpenTasks()
        ..readAgain();
      var list = client.slices.openTasks.value;
      expect(_ids(list.tasks), ['t1', 't2']);
      expect(list.isRead, isFalse);
      client.answerTasks(
        client.commandsOf<ReadTasks>().single,
        _page([_open('t2')]),
      );
      list = client.slices.openTasks.value;
      expect(_ids(list.tasks), ['t2']);
      expect(list.isRead, isTrue);
    });

    test('a page that was asked for before it is dropped', () {
      final client = _unread()..showOpenTasks();
      final early = client.idOf<ReadTasks>();
      client
        ..readAgain()
        ..reply(early, _page([_open('t1')]));
      expect(client.state.tasks.byId, isEmpty);
      expect(client.commandsOf<ReadTasks>(), hasLength(2));
    });

    test('nothing stays of them when the service offers them no more', () {
      final client = FakeClient(_state(tasks: [_open('t1')]))
        ..readAgain(abilities: const {});
      expect(client.slices.openTasks.value.tasks, isEmpty);
      expect(client.state.tasks[const TaskId('t1')], isNull);
    });
  });

  test('the tasks of a channel go with it, and those of a removed bot '
      'stay', () {
    final client =
        FakeClient(
            _state(
              tasks: [
                _ended('t1', at: 1),
                _ended('t2', at: 2, channel: 'site'),
              ],
            ),
          )
          ..event(const ChannelRemoved(channelId: ChannelId('site')))
          ..event(
            const BotRemoved(
              bot: RemovedBot(
                botId: _pipa,
                name: 'Pipa',
                look: firstLook,
                spaceId: SpaceId('s1'),
                channelId: _talk,
                removedAt: sampleAt,
                lastMessage: null,
              ),
            ),
          );
    expect(_ids(client.slices.endedTasks().value.tasks), ['t1']);
  });

  group('one task', () {
    test('of a removed bot keeps its name and its face', () {
      final gone = BotFace(
        botId: const BotId('gone'),
        name: 'Tomé',
        look: aBot('gone').look,
      );
      TaskRead one(List<BotFace>? bots) => TaskRead(
        position: BigInt.zero,
        task: aTask('t1', bot: 'gone', channel: 'c'),
        request: 'Fix the links',
        removedBots: bots,
      );
      for (final (bots, name) in [
        (null, null),
        ([gone], 'Tomé'),
      ]) {
        final page = _unread()..showTask(const TaskId('t1'));
        page.reply(page.idOf<ReadTask>(), one(bots));
        expect(writerIn(page.state, gone.botId)?.name, name);
      }

      final list = _unread()..showOpenTasks();
      list.reply(
        list.idOf<ReadTasks>(),
        TasksRead(
          position: BigInt.zero,
          tasks: [aTask('t1', bot: 'gone', channel: 'c')],
          hasOlder: false,
          removedBots: [gone],
        ),
      );
      expect(writerIn(list.state, gone.botId)?.name, 'Tomé');
    });

    test('is read with the message that began it, and again after a new '
        'state', () {
      const id = TaskId('t1');
      final client = _unread()..showTask(id);
      final view = client.slices.task(id);
      expect(view.value.task, isNull);
      client.reply(
        client.idOf<ReadTask>(),
        TaskRead(
          position: BigInt.zero,
          task: _open('t1'),
          request: 'Fix the links',
        ),
      );
      expect(view.value.task?.taskId, id);
      expect(view.value.request, 'Fix the links');
      expect(client.commandsOf<ReadTask>(), hasLength(1));
      client.readAgain();
      expect(view.value.request, 'Fix the links');
      expect(
        client.commandsOf<ReadTask>().where((c) => c.taskId == id),
        hasLength(2),
      );
    });

    test('that the service does not have says so, and is asked for once', () {
      const id = TaskId('t1');
      final client = _unread()..showTask(id);
      client.reject(
        client.idOf<ReadTask>(),
        CommandRejectionKnown.taskNotFound,
      );
      expect(
        client.slices.task(id).value.refusal,
        const Rejected(CommandRejectionKnown.taskNotFound),
      );
      client.showTask(id);
      expect(client.commandsOf<ReadTask>(), hasLength(1));
      client.readTasksAgain();
      expect(client.commandsOf<ReadTask>(), hasLength(2));
    });
  });

  test('a list that could not be read says why, and is read again when the '
      'owner asks', () {
    final client = _unread()..showOpenTasks();
    client.reject(client.idOf<ReadTasks>(), CommandRejectionKnown.notOffered);
    expect(
      client.slices.openTasks.value.refusal,
      const Rejected(CommandRejectionKnown.notOffered),
    );
    client.showOpenTasks();
    expect(client.commandsOf<ReadTasks>(), hasLength(1));
    client.readTasksAgain();
    expect(client.commandsOf<ReadTasks>(), hasLength(2));
    expect(client.slices.openTasks.value.refusal, isNull);
  });

  group('in a conversation', () {
    final messages = [
      for (final (at, id) in ['m1', 'm2', 'm3'].indexed)
        aMessage(id, channel: 'talk-pipa', sentAt: sampleTime(at * 100)),
    ];

    test('the line of a task that ended goes after the last message there was '
        'then', () {
      final client = FakeClient(
        _state(
          messages: messages,
          tasks: [
            _ended('t2', at: 150),
            _ended('t3', at: 900),
            _ended('other', at: 150, bot: 'nilo'),
            _open('t4'),
          ],
        ),
      );
      final lines = client.slices.taskEnds(_talk).value;
      expect(lines.map((after, tasks) => MapEntry(after?.value, _ids(tasks))), {
        'm2': ['t2'],
        'm3': ['t3'],
      });
    });

    test('one that ended before the messages held waits for them, and is first '
        'when there are no more', () {
      ClientState holding({required bool hasOlder}) {
        final state = _state(messages: messages, tasks: [_ended('t0', at: -5)]);
        return state.copyWith(
          histories: {_talk: History(messages, hasOlder: hasOlder)},
        );
      }

      expect(taskLines(holding(hasOlder: true), _talk), isEmpty);
      expect(taskLines(holding(hasOlder: false), _talk).keys, [null]);
    });

    test('ended tasks are read as far back as its messages go, and no '
        'further', () {
      final client = _unread(messages: messages)..show(_talk);
      ReadTasks last() =>
          client.commandsOf<ReadTasks>().where((c) => c.ended).last;
      int asked() =>
          client.commandsOf<ReadTasks>().where((c) => c.ended).length;
      expect((last().botId, last().before), (_pipa, null));
      client.answerTasks(last(), _page([_ended('t2', at: 50)], hasOlder: true));
      expect((asked(), last().before), (2, const TaskId('t2')));
      client.answerTasks(last(), _page([_ended('t1', at: -9)], hasOlder: true));
      expect(asked(), 2);
    });

    test('a channel reads the ended tasks of all', () {
      final client = _unread(messages: [aMessage('s1', channel: 'site')])
        ..show(const ChannelId('site'));
      expect(
        client.commandsOf<ReadTasks>().where((c) => c.ended).single.botId,
        isNull,
      );
    });

    test('a task of another conversation wakes nothing in it', () {
      final client = FakeClient(
        _state(messages: messages, tasks: [_open('t1')]),
      );
      var wakes = 0;
      client.slices.tasksIn(_talk).addListener(() => wakes++);
      client.slices.taskEnds(_talk).addListener(() => wakes++);
      client.slices.task(const TaskId('t1')).addListener(() => wakes++);
      client.event(TaskChanged(task: _open('n1', bot: 'nilo')));
      expect(wakes, 0);
      client.event(
        TaskChanged(task: _open('t1', state: const TaskStateWaiting())),
      );
      expect(wakes, 2);
    });
  });

  group('cancelling', () {
    const id = TaskId('t1');
    FakeClient working() => FakeClient(_state(tasks: [_open('t1')]));
    ActStatus? of(FakeClient client) => client.slices.task(id).value.cancel;
    final cancelled = _ended(
      't1',
      at: 9,
      outcome: const TaskOutcomeCancelled(),
    );

    test('is sent once, and stays until the app said what came of it', () {
      final client = working()
        ..cancelTask(id)
        ..cancelTask(id);
      expect(client.commandsOf<CancelTask>().single.taskId, id);
      expect(of(client), isA<Sending>());
      client
        ..heardCancel(id)
        ..event(TaskChanged(task: cancelled))
        ..accept(client.idOf<CancelTask>());
      expect(of(client), isA<Accepted>());
      client.heardCancel(id);
      expect(of(client), isNull);
      client.cancelTask(id);
      expect(client.commandsOf<CancelTask>(), hasLength(1));
    });

    test('tells of one that ended meanwhile, or that is there no more', () {
      for (final reason in const [
        CommandRejectionKnown.taskEnded,
        CommandRejectionKnown.taskNotFound,
      ]) {
        final client = working()..cancelTask(id);
        client.reject(client.idOf<CancelTask>(), reason);
        expect(of(client), Failed(Rejected(reason)));
        expect(
          client.state.tasks.byId.containsKey(id),
          reason == CommandRejectionKnown.taskEnded,
        );
      }
    });

    test('fails at once with no connection, and never goes later', () {
      final client = working();
      client
        ..put(client.state.copyWith(status: ConnectionStatus.offline))
        ..cancelTask(id);
      expect(of(client), const Failed(Unheard.noAnswer));
      expect(client.commands, isEmpty);
    });

    test('whose answer was lost shows what came of it, as the service says '
        'of the task', () {
      for (final (now, came) in [
        (cancelled, isA<Accepted>()),
        (
          _ended('t1', at: 9),
          equals(const Failed(Rejected(CommandRejectionKnown.taskEnded))),
        ),
        (_open('t1'), equals(const Failed(Unheard.noAnswer))),
        (null, equals(const Failed(Unheard.neverKnown))),
      ]) {
        final client = working()..cancelTask(id);
        final lost = disconnected(client.state);
        expect(lost.pending, isEmpty);
        final status = lost.tasks.cancels[id];
        expect(status, isA<Unsure>());
        final read = lost.copyWith(
          status: ConnectionStatus.live,
          tasks: lost.tasks.copyWith(byId: {id: ?now}),
        );
        final late = (status! as Unsure).until!;
        expect(settled(read, late).tasks.cancels[id], came);
        if (now != null && isTaskOpen(now)) {
          expect(settled(read, 0).tasks.cancels[id], isA<Unsure>());
        }
      }
    });
  });
}
