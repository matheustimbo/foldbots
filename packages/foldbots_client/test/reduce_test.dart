// The pure model against the contract: every recorded sequence replayed to its recorded end, and the
// rules a sequence does not reach. The port of apps/web/src/core/model.test.ts.
import 'dart:convert';

import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/src/reduce.dart';
import 'package:test/test.dart';

import 'support/sequences.dart';

const _at = Timestamp('2026-12-21T10:00:00Z');
const _owner = PersonId('p-owner');
const _bento = BotId('bot-bento');
const _dm = ChannelId('ch-bento');
const _other = ChannelId('ch-coral');
const _ask = BotRequestId('req-1');
const _me = ClientId('client-me');

Bot _bot({BotId id = _bento}) => Bot(
  botId: id,
  name: 'Bento',
  role: '',
  look: firstLook,
  pinned: false,
  activity: BotActivityKnown.idle,
);

Channel _channel({ChannelId id = _dm, MessagePreview? last}) => Channel(
  channelId: id,
  name: null,
  botIds: const [_bento],
  unread: 0,
  readUpTo: null,
  lastMessage: last,
);

Message _message(
  String id, {
  ChannelId channel = _dm,
  Author author = const BotAuthor(botId: _bento),
  String? text,
  Timestamp sentAt = _at,
  CommandId? commandId,
  MessageState state = MessageStateKnown.complete,
}) => Message(
  messageId: MessageId(id),
  channelId: channel,
  author: author,
  sentAt: sentAt,
  text: text ?? id,
  attachments: const [],
  commandId: commandId,
  state: state,
);

RequestSummary _summary({
  String id = 'req-1',
  BotId bot = _bento,
  Timestamp openedAt = _at,
  RequestPlace? place,
}) => RequestSummary(
  requestId: BotRequestId(id),
  botId: bot,
  channelId: _dm,
  openedAt: openedAt,
  title: 'May I run this command?',
  summary: const ClaimedSummary('May I push?'),
  place: place,
);

BotRequest _whole({BotRequestId id = _ask}) => BotRequest(
  requestId: id,
  botId: _bento,
  channelId: _dm,
  openedAt: _at,
  machine: 'tower',
  title: 'May I run this command?',
  summary: const ClaimedSummary('May I push?'),
  reason: null,
  detail: const RunCommand(
    command: CommandLine('git push'),
    directory: null,
    destination: [],
  ),
  approvals: const [ApprovalKnown.approveOnce],
  refusals: const [RefusalKnown.deny],
);

StateRead _stateRead({
  int position = 10,
  List<Channel>? channels,
  List<RequestSummary> requests = const [],
  AwayNotice? away,
  bool? spaceFull,
}) => StateRead(
  position: BigInt.from(position),
  space: const SpaceProfile(name: 'Lume'),
  owner: _owner,
  bots: [_bot()],
  channels: channels ?? [_channel()],
  requests: requests,
  away: away,
  spaceFull: spaceFull,
);

int _ids = 0;

/// Sends [command] and gives it [reply].
ClientState _asks(ClientState state, Command command, Reply reply) {
  final commandId = CommandId('command-${++_ids}');
  return received(
    sent(state, CommandEnvelope(commandId: commandId, command: command)),
    ReplyEnvelope(commandId: commandId, at: _at, reply: reply),
  );
}

ClientState _event(ClientState state, Event event, {int? seq}) => received(
  state,
  EventEnvelope(
    seq: seq == null
        ? (state.position ?? BigInt.zero) + BigInt.one
        : BigInt.from(seq),
    at: _at,
    event: event,
  ),
);

ClientState _live([StateRead? read]) => _asks(
  _asks(
    const ClientState(),
    const Hello(contractVersion: 2),
    const Welcome(contractVersion: 2, oldestContractVersion: 2, clientId: _me),
  ),
  const CommandReadState(),
  read ?? _stateRead(),
);

ClientState _page(
  ClientState state,
  List<Message> messages, {
  bool hasOlder = false,
  String? before,
}) => _asks(
  state,
  ReadMessages(
    channelId: _dm,
    before: before == null ? null : MessageId(before),
  ),
  MessagesRead(
    position: state.position ?? BigInt.zero,
    channelId: _dm,
    messages: messages,
    hasOlder: hasOlder,
  ),
);

List<String>? _idsOf(History? history) =>
    history?.messages.map((m) => m.messageId.value).toList();
List<String>? _held(ClientState state) => _idsOf(state.histories[_dm]);
List<String>? _shown(ClientState state) => _idsOf(shownHistory(state, _dm));

void main() {
  group('the recorded sequences', () {
    final all = sequences();

    test('are all here', () {
      expect(all.keys, [
        'approve_with_token.json',
        'bot_made_again.json',
        'bot_removed_while_read.json',
        'device_chain.json',
        'ended_older_than_page.json',
        'failed_message.json',
        'lost_piece.json',
        'notice_seen_late.json',
        'notices_of_removed_bots.json',
        'older_page_after_state.json',
        'reconnect_mid_stream.json',
        'request_place.json',
        'silent_peer.json',
        'update_at_the_computer.json',
        'update_changes_while_away.json',
        'update_fails_and_nothing_changed.json',
        'update_goes_back.json',
        'update_offer_gone.json',
        'update_two_devices.json',
      ]);
    });

    for (final MapEntry(key: name, value: sequence) in all.entries) {
      test('$name ends in its recorded state', () {
        var state = const ClientState();
        var ignored = 0;
        final commands = <String, Object?>{};
        final notes = Notes();
        for (final step in stepsOf(sequence)) {
          final text = jsonEncode(step['envelope']);
          switch (step['step']) {
            case 'holds':
              final (held, says) = heldBy(step, state);
              expect(held, says);
            case 'send':
              state = sent(state, CommandEnvelope.fromText(text));
            case 'disconnect':
              state = disconnected(state);
            case 'receive':
              final frame = ServiceFrame.fromText(text);
              final next = received(state, frame);
              if (frame case ReplyEnvelope(:final commandId, :final reply)) {
                commands[commandId.value] = outcomeOf(reply);
              } else if (identical(next, state)) {
                ignored++;
              }
              state = next;
          }
          notes.take(state);
        }
        final expected = sequence['expected']! as Json;
        expect({
          ...recorded(state),
          'ignored': ignored,
          'commands': commands,
          // The time that passes with nothing said is the client's, not the state's.
          'liveness': expected['liveness'],
          'links': notes.links,
          'made': notes.made,
        }, expected);
        // Every command had its final answer, so nothing is left waiting for one.
        expect(state.pending, isEmpty);
      });
    }
  });

  group('events', () {
    test("counts a piece's place in code points, not UTF-16 units", () {
      var state = _page(_live(), [
        _message('m-1', text: '👩\u200D💻', state: MessageStateKnown.writing),
      ]);
      state = _event(
        state,
        const MessageAppended(
          messageId: MessageId('m-1'),
          channelId: _dm,
          offset: 3,
          text: ' hi',
        ),
      );
      expect(state.owed.pages, isEmpty);
      state = _event(
        state,
        const MessageFinished(
          messageId: MessageId('m-1'),
          channelId: _dm,
          length: 6,
        ),
      );
      final message = state.histories[_dm]!.messages.single;
      expect(message.text, '👩\u200D💻 hi');
      expect(message.state, MessageStateKnown.complete);
    });

    test('changes nothing but the position for a kind it does not know, and '
        'for version 1 kinds', () {
      final before = _page(_live(), [_message('m-1')]);
      for (final event in const <Event>[
        EventUnknown({'type': 'botWaved'}),
        MessageDelta(messageId: MessageId('m-1'), delta: '?'),
      ]) {
        final after = _event(before, event);
        expect(after.position, BigInt.from(11));
        expect(after.histories, same(before.histories));
        expect(after.owed, same(before.owed));
        expect(recorded(after), {...recorded(before), 'position': '11'});
      }
    });

    test('changes nothing but the position for a task, whatever it holds', () {
      final before = _page(_live(), [_message('m-1')]);
      final tasks = frames(7, 'evt_task_changed');
      expect(tasks, contains('evt_task_changed_unknown.json'));
      for (final MapEntry(key: name, value: text) in tasks.entries) {
        final frame = ServiceFrame.fromText(text) as EventEnvelope;
        expect(frame.event, isA<TaskChanged>(), reason: name);
        final after = _event(before, frame.event);
        expect(recorded(after), {
          ...recorded(before),
          'position': '11',
        }, reason: name);
        expect(after.owed, same(before.owed), reason: name);
      }
    });

    test('a read of tasks is answered, and holds nothing', () {
      final before = _page(_live(), [_message('m-1')]);
      for (final MapEntry(key: name, value: text) in {
        ...frames(7, 'rpl_tasks_read'),
        ...frames(7, 'rpl_task_read'),
      }.entries) {
        final reply = (ServiceFrame.fromText(text) as ReplyEnvelope).reply;
        final after = _asks(
          before,
          reply is TaskRead
              ? const ReadTask(taskId: TaskId('t-1'))
              : const ReadTasks(ended: false),
          reply,
        );
        expect(after.pending, isEmpty, reason: name);
        expect(recorded(after), recorded(before), reason: name);
      }
    });

    test(
      'changes nothing but the position for a routine and its runs, whatever '
      'they hold',
      () {
        final before = _page(_live(), [_message('m-1')]);
        final told = {...frames(8, 'evt_routine'), ...frames(8, 'evt_run')};
        final kinds = <Type>{};
        for (final MapEntry(key: name, value: text) in told.entries) {
          final frame = ServiceFrame.fromText(text) as EventEnvelope;
          kinds.add(frame.event.runtimeType);
          final after = _event(before, frame.event);
          expect(recorded(after), {
            ...recorded(before),
            'position': '11',
          }, reason: name);
          expect(after.owed, same(before.owed), reason: name);
        }
        expect(kinds, {RoutineChanged, RoutineRemoved, RoutineRunChanged});
      },
    );

    test('what a command on routines answers is taken, and holds nothing', () {
      final before = _page(_live(), [_message('m-1')]);
      const routineId = RoutineId('r-1');
      final kinds = <Type>{};
      for (final MapEntry(key: name, value: text) in frames(
        8,
        'rpl_routine',
      ).entries) {
        final reply = (ServiceFrame.fromText(text) as ReplyEnvelope).reply;
        kinds.add(reply.runtimeType);
        final after = _asks(before, switch (reply) {
          RoutinesRead() => const ReadRoutines(),
          RoutineRunsRead() => const ReadRoutineRuns(routineId: routineId),
          _ => const CreateRoutine(
            plan: RoutinePlan(
              name: 'Resumo',
              text: 'Resuma.',
              botId: _bento,
              channelId: _dm,
              schedule: RoutineScheduleUnknown({'kind': 'monthly'}),
            ),
          ),
        }, reply);
        expect(after.pending, isEmpty, reason: name);
        expect(recorded(after), recorded(before), reason: name);
      }
      expect(kinds, {RoutinesRead, RoutineRunsRead, RoutineCreated});
    });

    test('owes the state for a bot, a channel or a request it should hold and '
        'does not', () {
      const ghost = BotId('bot-ghost');
      const id = MessageId('m-1');
      for (final lost in <Event>[
        const BotActivityChanged(botId: ghost, activity: BotActivityKnown.idle),
        MessageCreated(message: _message('m-1', channel: _other)),
        MessageCreated(
          message: _message('m-1', author: const BotAuthor(botId: ghost)),
        ),
        const MessageAppended(
          messageId: id,
          channelId: _other,
          offset: 0,
          text: '',
        ),
        const MessageFinished(messageId: id, channelId: _other, length: 0),
        const UnreadChanged(channelId: _other, unread: 1, readUpTo: null),
        const ChannelPreviewChanged(
          channelId: _other,
          preview: MessagePreview(
            messageId: id,
            author: BotAuthor(botId: _bento),
            sentAt: _at,
            text: '',
          ),
        ),
        BotRequestOpened(request: _summary(bot: ghost)),
        const BotRequestResolved(
          requestId: _ask,
          channelId: _dm,
          resolution: ResolutionExpired(),
        ),
      ]) {
        expect(
          _event(_live(), lost).owed.state,
          isTrue,
          reason: '${lost.runtimeType}',
        );
      }
      expect(
        _event(_live(), BotChanged(bot: _bot(id: ghost))).owed.state,
        isFalse,
      );
    });

    test('keeps why a message failed, and takes one whose reason the service '
        'did not say', () {
      final writing = _page(_live(), [
        _message('m-1', text: 'hi', state: MessageStateKnown.writing),
      ]);
      Message failed(FailureReason? reason) => _event(
        writing,
        MessageFailed(
          messageId: const MessageId('m-1'),
          channelId: _dm,
          length: 2,
          reason: reason,
        ),
      ).histories[_dm]!.messages.single;
      expect(failed(null).state, MessageStateKnown.failed);
      expect(failed(null).failure, isNull);
      for (final reason in const <FailureReason>[
        FailureReasonKnown.spaceFull,
        FailureReasonUnknown('tired'),
      ]) {
        expect(failed(reason).failure, reason);
      }
    });

    test('knows whether the space is full from the state and from the event, '
        'and not from an older service', () {
      expect(_live().spaceFull, isNull);
      final room = _live(_stateRead(spaceFull: false));
      expect(room.spaceFull, isFalse);
      expect(
        _event(room, const SpaceFullChanged(full: true)).spaceFull,
        isTrue,
      );
    });

    test("ignores a message's events when it holds the channel but not the "
        'message', () {
      final state = _event(
        _page(_live(), []),
        const MessageAppended(
          messageId: MessageId('m-old'),
          channelId: _dm,
          offset: 9,
          text: '?',
        ),
      );
      expect(state.owed.state, isFalse);
      expect(state.owed.pages, isEmpty);
    });

    test('dismisses only the notice the event names', () {
      final state = _live(
        _stateRead(
          away: const AwayNotice(since: _at, counts: [], dismissed: false),
        ),
      );
      bool? after(Timestamp since) =>
          _event(state, AwayDismissed(since: since)).away?.dismissed;
      expect(after(const Timestamp('2026-12-20T10:00:00Z')), isFalse);
      expect(after(_at), isTrue);
    });

    test('puts a channel first when its preview changes, whatever the '
        "preview's time says", () {
      MessagePreview preview(String sentAt) => MessagePreview(
        messageId: const MessageId('m'),
        author: const BotAuthor(botId: _bento),
        sentAt: Timestamp(sentAt),
        text: '',
      );
      final state = _live(
        _stateRead(
          channels: [
            _channel(last: preview('2026-12-21T09:00:00Z')),
            _channel(id: _other, last: preview('2026-12-21T09:00:00.5Z')),
          ],
        ),
      );
      expect(state.recent, const [_other, _dm]);
      expect(
        _event(
          state,
          ChannelPreviewChanged(
            channelId: _dm,
            preview: preview('2020-01-01T00:00:00Z'),
          ),
        ).recent,
        const [_dm, _other],
      );
    });

    test('holds a bounded history however many messages arrive, and says older '
        'ones exist', () {
      var state = _page(_live(), []);
      for (var i = 0; i < messagesHeld + 50; i++) {
        state = _event(state, MessageCreated(message: _message('m-$i')));
      }
      expect(_held(state), hasLength(messagesHeld));
      expect(_held(state)!.last, 'm-${messagesHeld + 49}');
      expect(state.histories[_dm]!.hasOlder, isTrue);
    });
  });

  group('history pages', () {
    test('shows what was on screen while the pages a state read dropped are '
        'read again', () {
      var state = _page(
        _page(_live(), [_message('m-3'), _message('m-4')], hasOlder: true),
        [_message('m-1'), _message('m-2')],
        before: 'm-3',
      );
      state = _asks(state, const CommandReadState(), _stateRead(position: 20));
      expect(_held(state), isNull);
      expect(_shown(state), ['m-1', 'm-2', 'm-3', 'm-4']);
      // The newest page meets what was shown: the rest stays above it until it is read again.
      state = _page(state, [_message('m-4'), _message('m-5')], hasOlder: true);
      expect(_held(state), ['m-4', 'm-5']);
      expect(_shown(state), ['m-1', 'm-2', 'm-3', 'm-4', 'm-5']);
      state = _page(state, [
        _message('m-1'),
        _message('m-2'),
        _message('m-3'),
      ], before: 'm-4');
      expect(state.faded, isEmpty);
      expect(_shown(state), ['m-1', 'm-2', 'm-3', 'm-4', 'm-5']);
    });

    test('drops what was on screen when the newest page does not meet it', () {
      var state = _asks(
        _page(_live(), [_message('m-1')]),
        const CommandReadState(),
        _stateRead(position: 40),
      );
      state = _page(state, [
        _message('m-30'),
        _message('m-31'),
      ], hasOlder: true);
      expect(_shown(state), ['m-30', 'm-31']);
    });

    test('tells why a page was not read, until it is asked again', () {
      const read = ReadMessages(channelId: _dm);
      final state = _asks(
        _live(),
        read,
        const CommandRejected(reason: CommandRejectionKnown.notFound),
      );
      expect(
        state.pageRefusals[_dm],
        const Rejected(CommandRejectionKnown.notFound),
      );
      expect(
        sent(
          state,
          const CommandEnvelope(commandId: CommandId('again'), command: read),
        ).pageRefusals,
        isEmpty,
      );
      // A reply of a kind this build does not know answers the read, and brings no page.
      expect(
        _asks(
          _live(),
          read,
          const ReplyUnknown({'type': 'x'}),
        ).pageRefusals[_dm],
        Unheard.unknownReply,
      );
    });

    test('drops a page of a channel it did not ask for', () {
      final state = _asks(
        _live(
          _stateRead(
            channels: [
              _channel(),
              _channel(id: _other),
            ],
          ),
        ),
        const ReadMessages(channelId: _dm),
        MessagesRead(
          position: BigInt.from(10),
          channelId: _other,
          messages: const [],
          hasOlder: false,
        ),
      );
      expect(state.histories, isEmpty);
    });
  });

  group("the owner's own messages", () {
    const post = CommandId('post-1');
    const person = PersonAuthor(personId: _owner);
    ClientState posts(ClientState state) => sent(
      state,
      const CommandEnvelope(
        commandId: post,
        command: PostMessage(channelId: _dm, text: 'hi', attachments: []),
      ),
    );
    final mine = _message('m-9', author: person, text: 'hi', commandId: post);
    ClientState replied(ClientState state, Reply reply) =>
        received(state, ReplyEnvelope(commandId: post, at: _at, reply: reply));
    ClientState accept(ClientState state) =>
        replied(state, const CommandAccepted(alreadyApplied: false));

    test('replaces the echo with the message that names its command, before or '
        'after the reply', () {
      final start = posts(_page(_live(), []));
      final echo = start.outgoing.single;
      expect(
        (echo.commandId, echo.textId, echo.channelId, echo.text),
        (post, post, _dm, 'hi'),
      );
      expect(echo.status, isA<Sending>());
      final eventFirst = _event(start, MessageCreated(message: mine));
      expect(eventFirst.outgoing, isEmpty);
      expect(accept(eventFirst).outgoing, isEmpty);
      final replyFirst = accept(start);
      expect(replyFirst.outgoing.single.status, isA<Accepted>());
      expect(
        _event(replyFirst, MessageCreated(message: mine)).outgoing,
        isEmpty,
      );
    });

    test('keeps the echo through another message with the same text', () {
      final state = _event(
        posts(_page(_live(), [])),
        MessageCreated(
          message: _message(
            'm-9',
            author: person,
            text: 'hi',
            commandId: const CommandId('post-of-another-client'),
          ),
        ),
      );
      expect(state.outgoing, hasLength(1));
    });

    test('drops an accepted echo once a newest page read after it arrives, and '
        'keeps one still on its way', () {
      expect(_page(accept(posts(_live())), [mine]).outgoing, isEmpty);
      // Newer messages pushed it off the page: the page was read after it was accepted, so it is history.
      expect(
        _page(accept(posts(_live())), [
          _message('m-50'),
        ], hasOlder: true).outgoing,
        isEmpty,
      );
      expect(_page(posts(_live()), [_message('m-1')]).outgoing, hasLength(1));
      expect(_page(posts(_live()), [mine]).outgoing, isEmpty);
    });

    test('shows a refused one with its reason, and holds a busy one until the '
        'caller gives up', () {
      ClientState reject(CommandRejection reason) =>
          replied(posts(_live()), CommandRejected(reason: reason));
      const invalid = Rejected(CommandRejectionKnown.invalid);
      const busy = Rejected(CommandRejectionKnown.busy);
      expect(
        reject(CommandRejectionKnown.invalid).outgoing.single.status,
        const Failed(invalid),
      );
      final waits = reject(CommandRejectionKnown.busy);
      expect(waits.outgoing.single.status, isA<Sending>());
      expect(waits.pending, contains(post));
      expect(
        refused(waits, post, const Failed(busy)).outgoing.single.status,
        const Failed(busy),
      );
    });
  });

  group('requests', () {
    const token = ApprovalToken('UmVhZE9uZVdlYjFSZXFQdXNoMQ');
    ClientState read(ClientState state, [BotRequest? request]) => _asks(
      state,
      const ReadRequest(requestId: _ask),
      RequestRead(request: request ?? _whole(), approvalToken: token),
    );
    ClientState waiting() => _live(_stateRead(requests: [_summary()]));

    test('holds the whole request with its token until it ends, and says how '
        'it ended and where', () {
      final state = read(_page(waiting(), [_message('m-1')]));
      expect(state.details[_ask]?.approvalToken, token);
      final done = _event(
        state,
        const BotRequestResolved(
          requestId: _ask,
          channelId: _dm,
          resolution: ClientAnswer(
            clientId: _me,
            answer: RequestAnswerKnown.approveOnce,
          ),
        ),
      );
      expect(done.requests, isEmpty);
      expect(done.details, isEmpty);
      final end = done.ended.single;
      expect(end.request.requestId, _ask);
      expect(end.after, const MessageId('m-1'));
      expect(
        end.resolution,
        isA<ClientAnswer>()
            .having((r) => r.clientId, 'clientId', _me)
            .having((r) => r.answer, 'answer', RequestAnswerKnown.approveOnce),
      );
    });

    test(
      'drops a whole request it did not ask for, or that ended meanwhile',
      () {
        expect(
          read(waiting(), _whole(id: const BotRequestId('req-2'))).details,
          isEmpty,
        );
        expect(read(_live()).details, isEmpty);
      },
    );

    group('their lines in the log', () {
      Timestamp opened(int minute) =>
          Timestamp('2026-12-21T10:${'$minute'.padLeft(2, '0')}:00Z');
      RequestSummary old(String id, int minute, [RequestPlace? place]) =>
          _summary(id: id, openedAt: opened(minute), place: place);
      RequestPlace after(String? id) =>
          RequestPlace(after: id == null ? null : MessageId(id));
      ClientState endedPage(
        ClientState state,
        List<RequestSummary> requests, {
        bool hasOlder = false,
        String? before,
      }) => _asks(
        state,
        ReadEndedRequests(
          channelId: _dm,
          before: before == null ? null : BotRequestId(before),
        ),
        EndedRequestsRead(
          position: BigInt.from(10),
          channelId: _dm,
          requests: [
            for (final request in requests)
              EndedRequest(
                request: request,
                resolution: const ResolutionExpired(),
              ),
          ],
          hasOlder: hasOlder,
        ),
      );
      Map<String?, List<String>> lines(ClientState state) => {
        for (final MapEntry(key: after, value: all) in endedLines(
          state,
          _dm,
        ).entries)
          after?.value: [for (final e in all) e.request.requestId.value],
      };
      final messages = [
        _message('m-1', sentAt: opened(10)),
        _message('m-2', sentAt: opened(20)),
      ];
      Event withdrawn(String id) => BotRequestResolved(
        requestId: BotRequestId(id),
        channelId: _dm,
        resolution: const ResolutionWithdrawn(),
      );
      ClientState asked(List<RequestSummary> requests) =>
          _live(_stateRead(requests: requests));

      test('stand where the bot asked, in the order it asked', () {
        final state = endedPage(_page(_live(), messages), [
          old('a', 5, after(null)),
          old('b', 12, after('m-1')),
          old('c', 13, after('m-1')),
          old('d', 30, after('m-2')),
          old('e', 40, after('m-1')),
        ]);
        // The last one's times say otherwise: a clock may be wrong, and the place is not.
        expect(lines(state), {
          null: ['a'],
          'm-1': ['b', 'c', 'e'],
          'm-2': ['d'],
        });
      });

      test('wait for the page of messages they stand among', () {
        final state = endedPage(_page(_live(), messages, hasOlder: true), [
          old('a', 5, after('m-0')),
          old('b', 12, after('m-1')),
        ]);
        expect(lines(state), {
          'm-1': ['b'],
        });
        expect(
          lines(
            _page(state, [_message('m-0', sentAt: opened(1))], before: 'm-1'),
          ),
          {
            'm-0': ['a'],
            'm-1': ['b'],
          },
        );
      });

      test('go by the times when the service does not know the place', () {
        expect(
          lines(
            endedPage(_page(_live(), messages), [old('a', 5), old('b', 12)]),
          ),
          {
            null: ['a'],
            'm-1': ['b'],
          },
        );
        expect(
          lines(
            endedPage(_page(_live(), messages, hasOlder: true), [old('a', 5)]),
          ),
          isEmpty,
        );
      });

      test(
        'take in one that ends now, once, whether or not a page holds them',
        () {
          final waits = asked([old('b', 12, after('m-1'))]);
          final without = _event(_page(waits, messages), withdrawn('b'));
          expect(lines(without), {
            'm-1': ['b'],
          });
          final both = _event(
            endedPage(_page(waits, messages), [
              old('a', 11, after('m-1')),
              old('c', 13, after('m-1')),
            ]),
            withdrawn('b'),
          );
          expect(lines(both), {
            'm-1': ['a', 'b', 'c'],
          });
          expect(
            [
              for (final all in endedLines(both, _dm).values)
                for (final e in all) e.watched,
            ],
            [false, true, false],
          );
          expect(lines(endedPage(without, [old('b', 12, after('m-1'))])), {
            'm-1': ['b'],
          });
        },
      );

      test('stay through a state read until they are read again, and then say '
          'how one missed ended', () {
        final waits = asked([old('b', 12, after('m-1'))]);
        final shown = endedPage(_page(waits, messages), [
          old('a', 11, after('m-1')),
        ]);
        final again = _asks(
          shown,
          const CommandReadState(),
          _stateRead(position: 12),
        );
        expect(lines(again), {
          'm-1': ['a', 'b'],
        });
        final read = endedPage(_page(again, messages), [
          old('a', 11, after('m-1')),
          old('b', 12, after('m-1')),
        ]);
        expect(
          endedLines(
            read,
            _dm,
          )[const MessageId('m-1')]?.map((e) => e.resolution),
          everyElement(isA<ResolutionExpired>()),
        );
      });

      test('keep one that ends now out of a page it is older than, which then '
          'comes with the older page', () {
        final waits = asked([
          old('a', 5, after('m-1')),
          old('d', 30, after('m-1')),
        ]);
        List<String> page(ClientState s) => [
          for (final e in s.endedPages[_dm]!.requests)
            e.request.requestId.value,
        ];
        final partial = endedPage(_page(waits, messages), [
          old('c', 20, after('m-1')),
        ], hasOlder: true);
        final both = _event(_event(partial, withdrawn('a')), withdrawn('d'));
        // The page goes back from where it was: what lies between is not skipped.
        expect(page(both), ['c', 'd']);
        expect(both.endedPages[_dm]!.hasOlder, isTrue);
        expect(endedBefore(both, _dm), const BotRequestId('c'));
        // What this client saw end shows all the while, and once.
        expect(lines(both), {
          'm-1': ['a', 'c', 'd'],
        });
        expect(
          lines(
            endedPage(both, [
              old('a', 5, after('m-1')),
              old('b', 12, after('m-1')),
            ], before: 'c'),
          ),
          {
            'm-1': ['a', 'b', 'c', 'd'],
          },
        );
        // A page that has them all takes in one of any age.
        expect(
          page(
            _event(
              endedPage(_page(waits, messages), [old('c', 20, after('m-1'))]),
              withdrawn('a'),
            ),
          ),
          ['a', 'c'],
        );
      });

      test('are read back to the first one once no older message is left, '
          'whatever their times', () {
        const b = BotRequestId('b');
        // They ended before the first message, and before the first page of them.
        final before = endedPage(_page(_live(), messages), [
          old('b', 5, after(null)),
        ], hasOlder: true);
        expect(endedBefore(before, _dm), b);
        expect(
          endedBefore(
            endedPage(before, [old('a', 4, after(null))], before: 'b'),
            _dm,
          ),
          isNull,
        );
        // A channel with no message.
        expect(
          endedBefore(
            endedPage(_page(_live(), []), [
              old('b', 5, after(null)),
            ], hasOlder: true),
            _dm,
          ),
          b,
        );
        // Not before the messages were read, nor while older ones may come.
        for (final state in [
          _live(),
          _page(_live(), messages, hasOlder: true),
        ]) {
          expect(
            endedBefore(
              endedPage(state, [old('b', 5, after(null))], hasOlder: true),
              _dm,
            ),
            isNull,
          );
        }
      });

      test('are read further back only while they may stand among the messages '
          'held', () {
        const b = BotRequestId('b');
        final state = endedPage(_page(_live(), messages, hasOlder: true), [
          old('b', 12, after('m-1')),
        ], hasOlder: true);
        expect(endedBefore(state, _dm), b);
        final more = endedPage(
          state,
          [old('a', 5, after('m-0'))],
          hasOlder: true,
          before: 'b',
        );
        expect(endedBefore(more, _dm), isNull);
        expect(
          endedBefore(
            _page(more, [_message('m-0', sentAt: opened(1))], before: 'm-1'),
            _dm,
          ),
          const BotRequestId('a'),
        );
        // A page that brings nothing new ends it, whatever it says.
        for (final nothingNew in [
          <RequestSummary>[],
          [old('b', 12, after('m-1'))],
        ]) {
          expect(
            endedBefore(
              endedPage(state, nothingNew, hasOlder: true, before: 'b'),
              _dm,
            ),
            isNull,
          );
        }
        // So does a refusal.
        expect(
          endedBefore(
            _asks(
              state,
              const ReadEndedRequests(channelId: _dm, before: b),
              const CommandRejected(reason: CommandRejectionKnown.notFound),
            ),
            _dm,
          ),
          isNull,
        );
      });
    });

    test('says a request ended, and not how, when a state read no longer lists '
        'it', () {
      final state = _asks(
        waiting(),
        const CommandReadState(),
        _stateRead(position: 12),
      );
      expect(state.ended.single.request.requestId, _ask);
      expect(state.ended.single.resolution, isNull);
    });

    test('remembers the newest ended requests, and no more, whether events or '
        'a state read ended them', () {
      expect(endedHeld, 30);
      final many = [
        for (var i = 0; i < endedHeld + 5; i++) _summary(id: 'req-$i'),
      ];
      final last = [for (final r in many.skip(5)) r.requestId];
      List<BotRequestId> ended(ClientState state) => [
        for (final e in state.ended) e.request.requestId,
      ];
      final start = _live(_stateRead(requests: many));
      var state = start;
      for (final RequestSummary(:requestId) in many) {
        state = _event(
          state,
          BotRequestResolved(
            requestId: requestId,
            channelId: _dm,
            resolution: const ResolutionExpired(),
          ),
        );
      }
      expect(ended(state), last);
      expect(
        ended(_asks(start, const CommandReadState(), _stateRead(position: 12))),
        last,
      );
    });

    test('reads a request again after an approval the service cannot tie to a '
        'read', () {
      ClientState answered(CommandRejection reason) => _asks(
        read(waiting()),
        const AnswerBotRequest(
          requestId: _ask,
          reply: OnceApproval(approvalToken: token),
        ),
        CommandRejected(reason: reason),
      );
      final state = answered(CommandRejectionKnown.notShown);
      expect(
        state.answers[_ask]?.status,
        const Failed(Rejected(CommandRejectionKnown.notShown)),
      );
      expect(state.details, isEmpty);
      expect(answered(CommandRejectionKnown.invalid).details, hasLength(1));
    });
  });

  group('a lost connection', () {
    test("forgets the reads it was waiting for, and keeps the owner's commands "
        'in order', () {
      var state = _live(_stateRead(requests: [_summary()]));
      for (final (i, command) in const <Command>[
        ReadMessages(channelId: _dm),
        PostMessage(channelId: _dm, text: 'one', attachments: []),
        ReadRequest(requestId: _ask),
        MarkRead(channelId: _dm, upTo: MessageId('m-1')),
        CommandReadState(),
      ].indexed) {
        state = sent(
          state,
          CommandEnvelope(commandId: CommandId('c-$i'), command: command),
        );
      }
      expect(disconnected(state).pending.values, [
        isA<PostMessage>(),
        isA<MarkRead>(),
      ]);
    });

    test('applies nothing twice when the new connection repeats an event', () {
      final created = MessageCreated(message: _message('m-1'));
      final back = disconnected(_event(_page(_live(), []), created, seq: 15));
      expect(_event(back, created, seq: 15), same(back));
    });
  });

  group("the owner's devices", _devices);
}

Device _device(String id, {String? addedBy, bool noticed = true}) => Device(
  clientId: ClientId(id),
  name: id.toUpperCase(),
  addedAt: const Timestamp('2026-12-01T10:00:00Z'),
  lastSeenAt: const Timestamp('2026-12-01T10:00:00Z'),
  way: DeviceWayKnown.network,
  noticed: noticed,
  addedBy: addedBy == null ? null : ClientId(addedBy),
);

void _devices() {
  const me = ClientId('me');
  const a = ClientId('a');
  const at = Timestamp('2026-12-01T12:00:00Z');
  const noAnswer = Failed(Unheard.noAnswer);
  final list = [
    _device('me'),
    _device('a'),
    _device('b', addedBy: 'a'),
    _device('c', addedBy: 'a'),
  ];
  var made = 0;
  (CommandId, ClientState) order(ClientState state, Command command) {
    final id = CommandId('device-command-${'${++made}'.padLeft(8, '0')}');
    return (id, sent(state, CommandEnvelope(commandId: id, command: command)));
  }

  ClientState reply(
    ClientState state,
    CommandId id,
    Reply said, {
    int clock = 0,
  }) =>
      received(state, ReplyEnvelope(commandId: id, at: at, reply: said), clock);
  ClientState read(
    ClientState state,
    List<Device>? devices, {
    String? openLinkId,
  }) {
    final (id, asking) = order(state, const CommandReadState());
    return reply(
      asking,
      id,
      StateRead(
        position: (state.position ?? BigInt.zero) + BigInt.one,
        space: const SpaceProfile(name: 'Lume'),
        owner: const PersonId('p'),
        bots: const [],
        channels: const [],
        requests: const [],
        away: null,
        devices: devices,
        openLinkId: openLinkId == null ? null : DeviceLinkId(openLinkId),
      ),
    );
  }

  ClientState happens(ClientState state, Event event) => received(
    state,
    EventEnvelope(
      seq: (state.position ?? BigInt.zero) + BigInt.one,
      at: at,
      event: event,
    ),
  );
  ClientState changed(ClientState state, List<Device> devices) =>
      happens(state, DevicesChanged(devices: devices));
  ClientState start([List<Device>? devices]) =>
      read(const ClientState(clientId: me), devices ?? list);
  ClientState older() => read(const ClientState(clientId: me), null);
  (CommandId, ClientState) removes(ClientState state) =>
      order(state, const RemoveDevice(clientId: a));
  List<String> names(Iterable<Device> devices) => [
    for (final d in devices) d.clientId.value,
  ];

  test('are none when the service is older than them', () {
    expect(older().devices, isNull);
    expect(newcomers(older()), isEmpty);
  });

  test('that came in and were not seen are new, this one apart, and one the '
      'owner just dismissed', () {
    final state = start([
      _device('me', noticed: false),
      _device('a', addedBy: 'me', noticed: false),
      _device('b', addedBy: 'me', noticed: false),
      _device('c'),
    ]);
    expect(names(newcomers(state)), ['a', 'b']);
    final (id, noticing) = order(state, const NoticeDevice(clientId: a));
    expect(names(newcomers(noticing)), ['b']);
    expect(
      names(
        newcomers(
          reply(
            noticing,
            id,
            const CommandRejected(reason: CommandRejectionKnown.invalid),
          ),
        ),
      ),
      ['a', 'b'],
    );
  });

  group('a removal', () {
    const gone = DevicesRemoved(clientIds: [a]);
    final without = [_device('me'), _device('b'), _device('c')];

    test('notes who came in by the device before it leaves, and shows them '
        'once it left', () {
      final (id, asked) = removes(start());
      expect(asked.removals[a], isA<Sending>());
      final note = asked.removed.single;
      expect((note.clientId, note.name, note.looked), (a, 'A', false));
      expect(note.letIn, const [ClientId('b'), ClientId('c')]);
      final answered = reply(asked, id, gone);
      expect(answered.removals[a], isA<Accepted>());
      final left = changed(answered, without);
      expect(left.removals, isEmpty);
      expect(
        aftermath(left.devices!, left.removed, me)?.left.map((l) => l.device),
        hasLength(2),
      );
      // One leaves by another device, and the other too: nobody is left to look at.
      expect(
        changed(left, [_device('me'), _device('c')]).removed,
        hasLength(1),
      );
      expect(changed(left, [_device('me')]).removed, isEmpty);
    });

    test('notes nothing that stays when the event comes before the answer', () {
      final (id, asked) = removes(start());
      final left = changed(asked, without);
      expect(left.removals, isEmpty);
      final answered = reply(left, id, gone);
      expect(answered.removals, isEmpty);
      expect(answered.removed.single.clientId, a);
    });

    test('that the service refuses says so, and forgets what it noted', () {
      final (id, asked) = removes(start());
      final failed = reply(
        asked,
        id,
        const CommandRejected(reason: CommandRejectionKnown.invalid),
      );
      expect(
        failed.removals[a],
        const Failed(Rejected(CommandRejectionKnown.invalid)),
      );
      expect(failed.removed, isEmpty);
    });

    test('whose answer never came is never sent again, and is told by the next '
        'list', () {
      final asked = disconnected(removes(start()).$2);
      expect(asked.pending, isEmpty);
      expect(asked.removals[a], const Unsure());
      final still = read(asked, list);
      expect(still.removals[a], noAnswer);
      expect(still.removed, isEmpty);
      final left = read(asked, without);
      expect(left.removals, isEmpty);
      expect(left.removed, hasLength(1));
    });

    const note = RemovedDevice(
      clientId: a,
      name: 'A',
      letIn: [ClientId('b')],
      looked: false,
    );

    test('that another tab asked for keeps its note here while the list '
        'changes', () {
      final noted = start().copyWith(removed: const [note]);
      final more = changed(noted, [...list, _device('new', addedBy: 'me')]);
      expect(more.removed, [same(note)]);
      final left = changed(more, without).removed.single;
      expect(left.clientId, note.clientId);
      expect(left.letIn, note.letIn);
    });

    test('noted before the app closed is told by the first list', () {
      const noted = ClientState(clientId: me, removed: [note]);
      expect(read(noted, list).removed, isEmpty);
      expect(read(noted, [_device('me'), _device('b')]).removed, hasLength(1));
    });
  });

  group('a link', () {
    const code = 'SECRETSECRETSECRETSECR';
    const id = DeviceLinkId('link');
    DeviceLinkMade link([String? address]) => DeviceLinkMade(
      linkId: id,
      code: const DeviceLinkCode(code),
      address: address,
      endsAt: const Timestamp('2026-12-01T12:05:00Z'),
    );
    ClientState open() {
      final (commandId, asked) = order(start(), const CommandMakeDeviceLink());
      expect((asked.link! as LinkMaking).commandId, commandId);
      return reply(asked, commandId, link('https://home.example'), clock: 1000);
    }

    ClientState ended(
      ClientState state,
      DeviceLinkEnding ending, {
      DeviceLinkId linkId = id,
    }) => happens(state, DeviceLinkEnded(linkId: linkId, ending: ending));
    LinkEnding endingOf(ClientState state) => (state.link! as LinkEnded).ending;

    test("is open for as long as the service says, by the client's clock", () {
      final made = open().link! as LinkOpen;
      expect(
        (made.linkId, made.code.value, made.address, made.endsAt),
        (id, code, 'https://home.example', 1000 + 5 * 60000),
      );
    });

    test('that nobody waits for any more is not kept', () {
      final (commandId, asked) = order(start(), const CommandMakeDeviceLink());
      expect(
        reply(asked.copyWith(link: (null,)), commandId, link()).link,
        isNull,
      );
    });

    for (final (name, said, check) in <(String, DeviceLinkEnding, Object)>[
      (
        'used by a new device',
        const UsedLink(clientId: ClientId('new')),
        isA<LinkUsed>()
            .having((e) => e.clientId, 'clientId', const ClientId('new'))
            .having((e) => e.again, 'again', isFalse),
      ),
      (
        'used by a device of the list',
        const UsedLink(clientId: ClientId('b')),
        isA<LinkUsed>().having((e) => e.again, 'again', isTrue),
      ),
      ('expired', const DeviceLinkEndingExpired(), LinkOver.expired),
      ('cancelled', const DeviceLinkEndingCancelled(), LinkOver.cancelled),
      ('replaced', const DeviceLinkEndingReplaced(), LinkOver.replaced),
      (
        'unknown',
        const DeviceLinkEndingUnknown({'how': 'later'}),
        LinkOver.over,
      ),
    ]) {
      test('that ends as $name drops its code, and says how', () {
        final state = ended(open(), said);
        expect((state.link! as LinkEnded).at, at);
        expect(endingOf(state), check);
      });
    }

    test('of another device ends nothing here', () {
      expect(
        ended(
          open(),
          const DeviceLinkEndingExpired(),
          linkId: const DeviceLinkId('other'),
        ).link,
        isA<LinkOpen>(),
      );
    });

    test('whose time is over by this clock is of no use, and how it ended is '
        'told later', () {
      final late = linkTimeOver(open());
      expect(endingOf(late), LinkOver.timeOver);
      expect((late.link! as LinkEnded).at, isNull);
      expect(
        endingOf(ended(late, const DeviceLinkEndingExpired())),
        LinkOver.expired,
      );
    });

    test('that a state read does not name is over, and no more is said of '
        'it', () {
      final away = disconnected(open());
      expect(away.link, isA<LinkOpen>());
      expect(read(away, list, openLinkId: 'link').link, isA<LinkOpen>());
      final over = read(away, [...list, _device('new', addedBy: 'me')]);
      expect(endingOf(over), LinkOver.over);
      expect((over.link! as LinkEnded).at, isNull);
    });

    test('the owner cancels is open until the service says that it is not', () {
      final (commandId, state) = order(open(), const EndDeviceLink(linkId: id));
      expect((state.link! as LinkOpen).cancel, isA<Sending>());
      final answered = reply(
        state,
        commandId,
        const CommandAccepted(alreadyApplied: false),
      );
      expect(endingOf(answered), LinkOver.cancelledHere);
      // The event comes before the answer, or after it.
      for (final first in [state, answered]) {
        final told = ended(first, const DeviceLinkEndingCancelled());
        expect(endingOf(told), LinkOver.cancelledHere);
        expect((told.link! as LinkEnded).at, at);
      }
      expect(
        endingOf(ended(state, const UsedLink(clientId: ClientId('new')))),
        isA<LinkUsed>(),
      );
      const busy = Failed(Rejected(CommandRejectionKnown.busy));
      final still = refused(state, commandId, busy).link! as LinkOpen;
      expect((still.code.value, still.cancel), (code, busy));
      expect(
        endingOf(
          reply(
            state,
            commandId,
            const CommandRejected(reason: CommandRejectionKnown.notFound),
          ),
        ),
        LinkOver.over,
      );
    });

    test('whose cancelling got no answer is told by the next state, and '
        'nothing waits to be sent', () {
      final away = disconnected(
        order(open(), const EndDeviceLink(linkId: id)).$2,
      );
      expect(away.pending, isEmpty);
      expect((away.link! as LinkOpen).cancel, isA<Sending>());
      final still = read(away, list, openLinkId: 'link');
      expect((still.link! as LinkOpen).cancel, noAnswer);
      expect(endingOf(read(away, list)), LinkOver.over);
    });

    test('that could not be made says why', () {
      final (commandId, asked) = order(start(), const CommandMakeDeviceLink());
      final failed = reply(
        asked,
        commandId,
        const CommandRejected(reason: CommandRejectionKnown.tooManyDevices),
      );
      expect(
        (failed.link! as LinkFailed).reason,
        const Rejected(CommandRejectionKnown.tooManyDevices),
      );
      final away = disconnected(asked);
      expect((away.link! as LinkFailed).reason, Unheard.noAnswer);
      expect(away.pending, isEmpty);
    });

    test('goes with everything else when this device is shut out', () {
      final out = shutOut(
        const BarredByService(EntryRefusalKnown.deviceRemoved),
        lostText: false,
      );
      expect((out.link, out.devices), (null, null));
      expect(out.removed, isEmpty);
    });
  });
}
