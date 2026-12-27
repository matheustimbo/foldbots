// The client against the stand-in service: both speak text frames, so every command and event here
// crosses the contract's codec. The port of apps/web/src/core/client.test.ts.
import 'dart:async';
import 'dart:convert';
import 'dart:math';

import 'package:characters/characters.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/src/text.dart';
import 'package:foldbots_client/testing.dart' show aMessage, aRequest;
import 'package:test/test.dart';

import 'support/clock.dart';
import 'support/scenario.dart';
import 'support/service.dart';
import 'support/setup.dart';

const _busy = CommandRejectionKnown.busy;
const _invalid = CommandRejectionKnown.invalid;
const _noAnswer = Failed(Unheard.noAnswer);
Failed _failed(CommandRejection reason) => Failed(Rejected(reason));

const _idle = BotActivityChanged(botId: bento, activity: BotActivityKnown.idle);

/// A transport that a test answers itself.
final class _Transport implements Transport {
  _Transport(this._connect);
  final Future<Connection> Function(TransportHandlers handlers, Abort abort)
  _connect;
  @override
  Future<Connection> connect(TransportHandlers handlers, Abort abort) =>
      _connect(handlers, abort);
}

final class _Deaf implements Connection {
  @override
  void send(String text) {}
  @override
  void close() {}
}

void main() {
  group('a connection', () {
    test('says hello with the version, reads the state, and only then sends '
        'the rest', () async {
      final s = await setUpClient();
      expect(s.kinds, [
        ['hello', 'readState'],
      ]);
      expect(
        (jsonDecode(s.wire.all.first) as Map<String, Object?>)['command'],
        {'type': 'hello', 'contractVersion': contractVersion},
      );
      expect(
        (
          s.state.status,
          s.state.clientId,
          s.state.position,
          s.state.space?.name,
        ),
        (ConnectionStatus.live, thisClient, BigInt.from(1000), 'Lume'),
      );
      s.client.show(bentoTalk);
      await s.clock.settle();
      expect(s.kinds.single, [
        'hello',
        'readState',
        'readMessages',
        'readEndedRequests',
      ]);
    });

    test('makes ids the service takes, a new one for each command', () async {
      final s = await setUpClient();
      s.client
        ..show(bentoTalk)
        ..postMessage(bentoTalk, 'Hi');
      await s.clock.settle();
      final ids = [for (final c in s.service.commands) c.commandId];
      expect(ids.toSet(), hasLength(ids.length));
      expect(ids.map((id) => id.value.length), everyElement(greaterThan(21)));
    });

    test(
      'stops for good when the service no longer serves its version',
      () async {
        final service = FakeService(awaySpace())
          ..refuseNext(CommandRejectionKnown.unsupportedVersion, Hello);
        final clock = Clock();
        final client = FoldClient(service, setTimer: clock.setTimer)..start();
        addTearDown(client.stop);
        await clock.settle();
        expect(client.state.status, ConnectionStatus.outdated);
        await clock.advance(10 * reconnectMaxMs);
        expect(client.state.status, ConnectionStatus.outdated);
        expect(service.received<Hello>(), hasLength(1));
      },
    );

    test('reads the state and the pages on screen again after a drop, keeping '
        'what it showed meanwhile', () async {
      final s = await setUpClient();
      s.client.show(bentoTalk);
      await s.clock.settle();
      final before = s.texts()!;
      s.service.dropConnections();
      expect(s.state.status, ConnectionStatus.offline);
      s.service.post(
        bentoTalk,
        const BotAuthor(botId: bento),
        'While it was down',
      );
      expect(s.texts(), before);
      await s.clock.advance(500);
      expect(s.state.status, ConnectionStatus.live);
      expect(s.kinds.last, [
        'hello',
        'readState',
        'readMessages',
        'readEndedRequests',
      ]);
      expect(s.texts(), [...before, 'While it was down']);
    });

    test('waits longer after each failure, never past the most, and starts '
        'over only after a stable while', () async {
      final s = await setUpClient();
      final before = s.clock.waits.length;
      s.service
        ..refuseConnections(refuse: true)
        ..dropConnections();
      await s.clock.advance(200000);
      final since = s.clock.waits.skip(before);
      expect(since.where((ms) => ms != connectTimeoutMs).take(9), [
        500,
        1000,
        2000,
        4000,
        8000,
        16000,
        reconnectMaxMs,
        reconnectMaxMs,
        reconnectMaxMs,
      ]);
      s.service.refuseConnections(refuse: false);
      while (s.state.status != ConnectionStatus.live) {
        await s.clock.advance(1000);
      }
      s.service.dropConnections(); // it lasted less than the stable while
      expect(s.clock.waits.last, reconnectMaxMs);
      await s.clock.advance(reconnectMaxMs + stableMs);
      s.service.dropConnections();
      expect(s.clock.waits.last, 500);
    });

    test('waits between half and all of each delay', () async {
      final s = await setUpClient(random: () => 0);
      s.service.dropConnections();
      expect(s.clock.waits.last, 250);
    });

    test('gives up on a transport that never connects, and on a command never '
        'answered', () async {
      final clock = Clock();
      var connects = 0;
      final client = FoldClient(
        _Transport((_, _) async {
          connects++;
          return connects == 1 ? Completer<Connection>().future : _Deaf();
        }),
        setTimer: clock.setTimer,
        now: clock.now,
        random: () => 0,
      )..start();
      addTearDown(client.stop);
      await clock.advance(connectTimeoutMs);
      expect(client.state.status, ConnectionStatus.offline);
      await clock.advance(250);
      expect(connects, 2);
      await clock.advance(pingAfterMs + giveUpAfterMs - 1);
      expect(client.state.status, ConnectionStatus.connecting);
      await clock.advance(1);
      expect(client.state.status, ConnectionStatus.offline);
    });

    test(
      'starts over from a state read after a frame it cannot decode',
      () async {
        final s = await setUpClient();
        s.service.sendText(
          '{"seq":"1001","at":"2026-12-21T10:00:00Z",'
          '"event":{"type":"botChanged"}}',
        );
        await s.clock.settle();
        expect(s.state.status, ConnectionStatus.offline);
        await s.clock.advance(500);
        expect(s.state.status, ConnectionStatus.live);
        expect(s.kinds, [
          ['hello', 'readState'],
          ['hello', 'readState'],
        ]);
      },
    );

    test('sends nothing more after stop, and leaves no timer', () async {
      final s = await setUpClient();
      s.client
        ..postMessage(bentoTalk, 'Hi')
        ..stop();
      await s.clock.settle();
      expect(s.service.received<PostMessage>(), isEmpty);
      expect(s.clock.pending, 0);
    });
  });

  group('a service that goes quiet', () {
    int pings(Setup s) => s.service.received<CommandPing>().length;

    test('is asked whether it is there after a quiet while, and kept as long '
        'as anything arrives', () async {
      final s = await setUpClient();
      await s.clock.advance(pingAfterMs - 1);
      expect(pings(s), 0);
      s.service.emit(_idle);
      await s.clock.advance(pingAfterMs - 1);
      expect(pings(s), 0);
      await s.clock.advance(1);
      expect(pings(s), 1);
      await s.clock.advance(10 * pingAfterMs);
      expect(pings(s), 11);
      expect(s.state.status, ConnectionStatus.live);
      expect(s.state.pending, isEmpty);
      expect(s.service.received<Hello>(), hasLength(1));
    });

    test('is given up within the two waits together, with no command '
        'waiting', () async {
      final s = await setUpClient();
      s.service.goSilent(silent: true);
      await s.clock.advance(pingAfterMs + giveUpAfterMs - 1);
      expect(s.state.status, ConnectionStatus.live);
      await s.clock.advance(1);
      expect(s.state.status, ConnectionStatus.offline);
      s.service.goSilent(silent: false);
      await s.clock.advance(500);
      expect(s.state.status, ConnectionStatus.live);
    });

    test(
      'gets one ping at a time, and any frame counts as its answer',
      () async {
        final s = await setUpClient();
        // The ping is lost, and what the service says later is not. Each time it says something, the
        // client has been quiet for long enough to ask again.
        final heard = s.service.commands.length;
        s.service.goSilent(silent: true);
        await s.clock.advance(pingAfterMs);
        s.service.goSilent(silent: false);
        for (var i = 0; i < 2; i++) {
          s.service.emit(_idle);
          await s.clock.advance(pingAfterMs + 1000);
        }
        expect(s.service.commands, hasLength(heard));
        expect(s.kinds.first.where((kind) => kind == 'ping'), hasLength(1));
        expect(s.state.status, ConnectionStatus.live);
      },
    );

    test('is there when it is busy', () async {
      final s = await setUpClient();
      s.service.refuseNext(_busy, CommandPing);
      await s.clock.advance(2 * pingAfterMs - 1);
      expect(pings(s), 1); // it was answered: it does not go again
      await s.clock.advance(pingAfterMs);
      expect(s.state.status, ConnectionStatus.live);
      expect(s.service.received<Hello>(), hasLength(1));
    });

    test('is not asked when it is older than the ping, and its silence says '
        'nothing', () async {
      final s = await setUpClient(version: 2);
      await s.clock.advance(100 * pingAfterMs);
      expect(pings(s), 0);
      expect(s.state.status, ConnectionStatus.live);
      expect(s.state.pending, isEmpty);
      expect(s.service.received<Hello>(), hasLength(1));
      // A command it does not answer still tells.
      s.service.goSilent(silent: true);
      s.client.postMessage(bentoTalk, 'Hi');
      await s.clock.advance(replyTimeoutMs);
      expect(s.state.status, ConnectionStatus.offline);
    });
  });

  group('a slow network', () {
    int Function(String? reply) page(int ms) =>
        (reply) => reply == 'messagesRead' ? ms : 0;

    test('brings in the end a page that takes longer than the first '
        'wait', () async {
      final s = await setUpClient(takes: page(45000));
      s.client.show(bentoTalk);
      await s.clock.advance(5 * 60000);
      expect(s.texts(), isNotEmpty);
      expect(s.state.status, ConnectionStatus.live);
      // Cut at the first wait and at the second one, and not at the third.
      expect(s.service.received<Hello>().length, lessThanOrEqualTo(3));
    });

    test('brings in the end a page of the largest size at 10 kB a '
        'second', () async {
      final s = await setUpClient(takes: page(frameMaxBytes ~/ 10));
      s.client.show(bentoTalk);
      await s.clock.advance(10 * 60000);
      expect(s.texts(), isNotEmpty);
      expect(s.state.status, ConnectionStatus.live);
      // Each connection waited twice as long as the one before it, and the fifth long enough.
      expect(s.service.received<Hello>().length, lessThanOrEqualTo(5));
    });

    test('asks less and less often for a page it cannot bring', () async {
      const never = 10 * 60000;
      final s = await setUpClient(takes: page(never));
      s.client.show(bentoTalk);
      await s.clock.advance(20 * 60000);
      const growing = [500, 1000, 2000, 4000, 8000, 16000];
      expect(s.clock.waits.where(growing.contains), growing);
      // Neither the silence nor a command without an answer is borne for longer than this.
      const most = pingAfterMs + giveUpAfterMaxMs;
      expect(
        s.clock.waits.where((ms) => ms != never).reduce(max),
        lessThanOrEqualTo(most),
      );
      // Each connection waits the longest there is, and then the longest between two.
      expect(
        s.service.received<Hello>().length,
        lessThan(20 * 60000 / most + 4),
      );
    });

    test(
      'keeps waiting for the answers behind one that is on its way',
      () async {
        final s = await setUpClient(
          seed: requestsSpace(),
          takes: (reply) => reply == 'requestRead' ? 20000 : 0,
        );
        await s.clock.advance(0);
        final ids = [for (final r in s.state.requests) r.requestId];
        expect(ids, hasLength(4));
        ids.forEach(s.client.showRequest);
        await s.clock.advance(90000);
        expect(ids.where(s.state.details.containsKey), ids);
        expect(s.service.received<Hello>(), hasLength(1));
      },
    );

    test('is quick again once a ping is answered in time: a silence is noticed '
        'as at first, and the first wait follows', () async {
      var slow = 45000;
      final s = await setUpClient(takes: (reply) => page(slow)(reply));
      s.client.show(bentoTalk);
      await s.clock.advance(5 * 60000);
      expect(s.texts(), isNotEmpty);
      slow = 0;
      await s.clock.advance(3 * pingAfterMs);
      s.service.emit(_idle);
      await s.clock.advance(0);
      s.service.goSilent(silent: true);
      await s.clock.advance(pingAfterMs + giveUpAfterMs - 1);
      expect(s.state.status, ConnectionStatus.live);
      await s.clock.advance(1);
      expect(s.state.status, ConnectionStatus.offline);
      s.service.goSilent(silent: false);
      await s.clock.advance(reconnectFirstMs);
      expect(s.state.status, ConnectionStatus.live);
    });
  });

  group('a service that turns the client away', () {
    const reason = CloseReasonKnown.tooManyConnections;

    test('keeps the reason while it tries again, less and less often, until it '
        'gets in', () async {
      final s = await setUpClient();
      s.service
        ..turnAway(reason.wire)
        ..dropConnections();
      expect(s.state.closed, isNull);
      await s.clock.advance(500);
      expect(s.state.status, ConnectionStatus.offline);
      expect(s.state.closed, reason);
      await s.clock.advance(1000);
      expect(s.state.closed, reason);
      expect(s.clock.waits.last, greaterThan(1999));
      s.service.turnAway(null);
      await s.clock.advance(reconnectMaxMs);
      expect(s.state.status, ConnectionStatus.live);
      expect(s.state.closed, isNull);
    });

    test('forgets the reason once a connection breaks with none, and takes one '
        'it does not know as a lost connection', () async {
      final s = await setUpClient();
      s.service
        ..turnAway(reason.wire)
        ..dropConnections();
      await s.clock.advance(500);
      s.service.refuseConnections(refuse: true);
      await s.clock.advance(1000);
      expect(s.state.status, ConnectionStatus.offline);
      expect(s.state.closed, isNull);
      s.service.refuseConnections(refuse: false);
      for (final reason in ['maintenance', null]) {
        s.service.turnAway(reason);
        await s.clock.advance(reconnectMaxMs);
      }
      expect(s.state.status, ConnectionStatus.live);
      // No reason of the contract is this long.
      s.service.dropConnections('x' * 65);
      expect(s.state.status, ConnectionStatus.offline);
      expect(s.state.closed, isNull);
    });
  });

  group('the requests that ended', () {
    List<String> lines(Setup s) => [
      for (final all in endedLines(s.state, coralTalk).values)
        for (final e in all) e.request.requestId.value,
    ];

    test('are read with the messages on screen, as far back as those go, and '
        'again after a reconnect', () async {
      final s = await setUpClient(seed: requestsSpace());
      final ids = [
        for (var i = 0; i < endedPageSize + 3; i++) 'request-old-$i',
      ];
      // The newest page of messages goes back 16 hours: all but the first belong to it.
      for (final (i, id) in ids.indexed) {
        s.service
          ..ask(
            aRequest(
              id,
              channel: coralTalk.value,
              bot: coral.value,
              openedAt: ago(minutes: i == 0 ? 2990 : 50 - i),
              detail: listCommand,
            ),
          )
          ..resolve(BotRequestId(id), const ResolutionExpired());
      }
      await s.clock.settle();
      s.client.show(coralTalk);
      await s.clock.settle();
      expect(
        [
          for (final r in s.service.received<ReadEndedRequests>())
            r.before?.value,
        ],
        [null, ids[3]],
      );
      expect(lines(s), ids.skip(1));
      s.service.dropConnections();
      await s.clock.advance(500);
      expect(s.service.received<ReadEndedRequests>(), hasLength(4));
      expect(lines(s), ids.skip(1));
    });

    test('are asked for once when the service refuses, and never of an older '
        'service', () async {
      final s = await setUpClient();
      s.service.refuseNext(CommandRejectionKnown.notFound, ReadEndedRequests);
      s.client.show(bentoTalk);
      await s.clock.advance(60000);
      expect(s.service.received<ReadEndedRequests>(), hasLength(1));
      expect(s.state.status, ConnectionStatus.live);
      final old = await setUpClient(version: 2);
      old.client.show(bentoTalk);
      await old.clock.advance(60000);
      expect(old.service.received<ReadEndedRequests>(), isEmpty);
      expect(old.texts(), isNotEmpty);
    });
  });

  group('commands', () {
    test('sends the same envelope again after a lost answer, and the service '
        'applies it once', () async {
      final s = await setUpClient();
      s.client.show(bentoTalk);
      s.service.loseNextReply();
      final id = s.client.postMessage(bentoTalk, 'You may push').single;
      await s.clock.settle();
      expect(s.state.status, ConnectionStatus.offline);
      expect(s.service.applied(id), isTrue);
      await s.clock.advance(500);
      expect(s.service.receivedCount(id), 2);
      final posts = s.wire.all.where((t) => t.contains('postMessage')).toList();
      expect(posts, hasLength(2));
      expect(posts.first, posts.last);
      expect(s.state.outgoing, isEmpty);
      expect(s.texts()!.where((t) => t == 'You may push'), hasLength(1));
    });

    test(
      'keeps what the owner writes offline, and sends it in order',
      () async {
        final s = await setUpClient();
        s.service.dropConnections();
        for (final text in ['one', 'two', 'three']) {
          s.client.postMessage(bentoTalk, text);
        }
        expect(
          s.state.outgoing.map((o) => o.status),
          everyElement(isA<Sending>()),
        );
        await s.clock.advance(500);
        expect(s.service.texts(bentoTalk).reversed.take(3), [
          'three',
          'two',
          'one',
        ]);
        expect(s.state.outgoing, isEmpty);
      },
    );

    test('asks a busy service again with the same envelope, without letting '
        'the next message pass', () async {
      final s = await setUpClient();
      s.service.refuseNext(_busy);
      final first = s.client.postMessage(bentoTalk, 'one').single;
      s.client.postMessage(bentoTalk, 'two');
      await s.clock.settle();
      expect(s.service.received<PostMessage>().map((c) => c.text), ['one']);
      await s.clock.advance(1000);
      expect(s.service.receivedCount(first), 2);
      expect(s.service.texts(bentoTalk).reversed.take(2), ['two', 'one']);
      final sent = s.wire.all.where((t) => t.contains('"one"'));
      expect(sent, hasLength(2));
      expect(sent.first, sent.last);
    });

    test('shows a message not sent when the service stays busy, and sends it '
        'again when asked', () async {
      final s = await setUpClient();
      for (var i = 0; i < busyTries; i++) {
        s.service.refuseNext(_busy);
      }
      final id = s.client.postMessage(bentoTalk, 'one').single;
      await s.clock.advance(60000);
      expect(s.service.receivedCount(id), busyTries);
      expect(s.state.outgoing.single.commandId, id);
      expect(s.state.outgoing.single.status, _failed(_busy));
      s.client.retry(id);
      await s.clock.settle();
      expect(s.service.receivedCount(id), busyTries + 1);
      expect(s.service.texts(bentoTalk).last, 'one');
      expect(s.state.outgoing, isEmpty);
    });

    test('sends as a new message what the service refused for a full '
        'space', () async {
      final s = await setUpClient();
      s.service.emit(const SpaceFullChanged(full: true));
      final id = s.client.postMessage(bentoTalk, 'one').single;
      await s.clock.settle();
      expect(
        s.state.outgoing.single.status,
        _failed(CommandRejectionKnown.spaceFull),
      );
      s.service.emit(const SpaceFullChanged(full: false));
      s.client.retry(id);
      await s.clock.settle();
      expect(s.service.receivedCount(id), 1);
      expect(s.service.texts(bentoTalk).last, 'one');
      expect(s.state.outgoing, isEmpty);
    });

    test('is for the bots it names, in every part and each time it is '
        'sent', () async {
      final s = await setUpClient();
      final text = 'a' * textMax + 'b';
      List<List<BotId>?> asked() => [
        for (final c in s.service.received<PostMessage>()) c.to,
      ];
      s.service.emit(const SpaceFullChanged(full: true));
      final id = s.client.postMessage(bentoTalk, text, to: [bento]).first;
      s.client.postMessage(bentoTalk, 'to all');
      await s.clock.settle();
      final [chosen, all] = outgoingTexts(s.state, bentoTalk);
      expect(
        [chosen.to, all.to],
        [
          [bento],
          null,
        ],
      );
      s.service.emit(const SpaceFullChanged(full: false));
      final before = asked().length;
      s.client.retry(id);
      await s.clock.settle();
      expect(asked().sublist(before), [
        [bento],
        [bento],
      ]);
      expect(s.service.texts(bentoTalk).last, 'b');
    });

    test('gives the owner back a text that was not sent', () async {
      final s = await setUpClient();
      s.service.refuseNext(_invalid);
      final id = s.client.postMessage(bentoTalk, 'one').single;
      await s.clock.settle();
      expect(s.client.takeBack(id), 'one');
      expect(s.state.outgoing, isEmpty);
    });

    group('a text of several parts', () {
      final parts = [for (final c in 'abc'.split('')) c * textMax];
      Iterable<String> posted(Setup s) =>
          s.service.texts(bentoTalk).where((text) => text.length == textMax);

      test('sends no part before the ones ahead of it were accepted, also '
          'after one stops and is sent again', () async {
        final s = await setUpClient();
        for (var i = 0; i < busyTries; i++) {
          s.service.refuseNext(_busy);
        }
        final ids = s.client.postMessage(bentoTalk, parts.join());
        expect(ids, hasLength(3));
        await s.clock.advance(60000);
        expect(posted(s), isEmpty);
        expect(
          s.state.outgoing.map((o) => o.status),
          everyElement(isA<Failed>()),
        );
        // What the owner writes meanwhile is another text: it does not wait.
        s.client.postMessage(bentoTalk, 'another');
        await s.clock.settle();
        expect(s.service.texts(bentoTalk).last, 'another');
        s.client.retry(ids.first);
        await s.clock.settle();
        expect(posted(s), parts);
        expect(s.state.outgoing, isEmpty);
        expect(ids.map(s.service.applied), everyElement(isTrue));
      });

      test(
        'has one state on screen, holding what was not accepted yet',
        () async {
          final s = await setUpClient();
          final whole = s.client.slices.outgoing(bentoTalk);
          final id = s.client.postMessage(bentoTalk, parts.join()).first;
          expect(whole.value, [
            OutgoingText(id: id, text: parts.join(), status: const Sending()),
          ]);
          s.service.refuseNext(_invalid); // the first part
          await s.clock.settle();
          expect(whole.value, [
            OutgoingText(id: id, text: parts.join(), status: _failed(_invalid)),
          ]);
          expect(s.service.received<PostMessage>(), hasLength(1));
          s.client.dismiss(id);
          expect(whole.value, isEmpty);
          await s.clock.advance(60000);
          s.service.dropConnections();
          await s.clock.advance(500);
          expect(posted(s), isEmpty);
        },
      );
    });

    test('never sends a rejected command again, not even when asked or after a '
        'reconnect', () async {
      final s = await setUpClient();
      s.service.refuseNext(_invalid);
      final id = s.client.postMessage(bentoTalk, 'refused').single;
      await s.clock.settle();
      expect(s.state.outgoing.single.status, _failed(_invalid));
      s.client.retry(id);
      s.service.dropConnections();
      await s.clock.advance(500);
      expect(s.service.receivedCount(id), 1);
      s.client.dismiss(id);
      expect(s.state.outgoing, isEmpty);
    });

    test('never sends again the bytes the service closed the connection '
        'over', () async {
      final s = await setUpClient();
      // No answer arrives: the close is what the client hears.
      s.service.loseNextReply();
      final id = s.client.postMessage(bentoTalk, 'it could not read').single;
      s.service.dropConnections(CloseReasonKnown.undecodableFrame.wire);
      await s.clock.advance(500);
      expect(s.state.status, ConnectionStatus.live);
      expect(s.state.outgoing.single.status, const Failed(Unheard.undecodable));
      s.client.retry(id);
      await s.clock.advance(reconnectMaxMs);
      expect(s.wire.all.toSet(), hasLength(s.wire.all.length));
    });

    test('does not send a frame the service could not decode', () async {
      final s = await setUpClient(seed: requestsSpace());
      s.client.showRequest(access);
      await s.clock.settle();
      s.client.answer(access, OwnNote('x' * 4001));
      await s.clock.settle();
      expect(s.state.answers[access]?.status, _failed(_invalid));
      expect(s.service.received<AnswerBotRequest>(), isEmpty);
      expect(s.state.status, ConnectionStatus.live);
    });

    test("splits a text past the contract's bound into messages that hold all "
        'of it', () async {
      final s = await setUpClient();
      final text = '${'palavra ' * 2500}\n${'👩\u200D💻' * 6000}';
      expect(s.client.postMessage(bentoTalk, text), hasLength(3));
      await s.clock.settle();
      final posted = [
        for (final c in s.service.received<PostMessage>()) c.text,
      ];
      expect(posted.join(), text);
      expect(posted.map(codePoints), everyElement(lessThanOrEqualTo(textMax)));
      expect(posted.first, endsWith('palavra '));
    });

    test('splits at a line break when a piece has one near its end', () {
      expect(
        splitText('${'a ' * 6000}\n${'b ' * 6000}').first,
        '${'a ' * 6000}\n',
      );
      expect(splitText('short'), ['short']);
    });

    test('splits between whole characters, never inside a letter with its '
        'marks or a composed emoji', () {
      for (final character in 'e\u0301👩\u200D💻🇧🇷👍🏽'.characters) {
        for (
          var before = textMax - codePoints(character);
          before <= textMax;
          before++
        ) {
          final text = '${'a' * before}${character}end';
          final pieces = splitText(text);
          expect(pieces.join(), text);
          expect(pieces, hasLength(2));
          expect(pieces.where((p) => p.contains(character)), hasLength(1));
          expect(
            pieces.map(codePoints),
            everyElement(lessThanOrEqualTo(textMax)),
          );
        }
      }
      // One character longer than a message has to be cut, and still loses nothing.
      final endless = 'a${'\u0301' * (2 * textMax)}';
      expect(splitText(endless).join(), endless);
      expect(
        splitText(endless).map(codePoints),
        everyElement(lessThanOrEqualTo(textMax)),
      );
    });

    test('dismisses the away notice once', () async {
      final s = await setUpClient();
      s.client
        ..dismissAway()
        ..dismissAway();
      await s.clock.settle();
      s.client.dismissAway();
      await s.clock.settle();
      expect(s.service.received<DismissAway>(), hasLength(1));
      expect(s.state.away?.dismissed, isTrue);
    });
  });

  group('requests', () {
    const once = PlainChoice.approveOnce;
    const deny = PlainChoice.deny;
    List<RequestReply> replies(Setup s) => [
      for (final c in s.service.received<AnswerBotRequest>()) c.reply,
    ];
    Matcher approvedWith(ApprovalToken? token) =>
        isA<OnceApproval>().having((r) => r.approvalToken, 'token', token);

    /// A client that shows these requests, and has read them.
    Future<Setup> reads(List<BotRequestId> ids, {Seed? seed}) async {
      final s = await setUpClient(seed: seed);
      ids.forEach(s.client.showRequest);
      await s.clock.settle();
      return s;
    }

    test('reads a request only while it is on screen', () async {
      final s = await setUpClient();
      expect(s.service.received<ReadRequest>(), isEmpty);
      s.client
        ..showRequest(pending)
        ..showRequest(pending);
      await s.clock.settle();
      expect(s.service.received<ReadRequest>(), hasLength(1));
      expect(s.state.details[pending]?.request.detail, isA<RunCommand>());
    });

    test('does not approve what this client has not read, and approves with '
        'the token of its read', () async {
      final s = await setUpClient();
      expect(s.client.answer(pending, once), isFalse);
      s.client.showRequest(pending);
      await s.clock.settle();
      final token = s.state.details[pending]?.approvalToken;
      expect(s.client.answer(pending, once), isTrue);
      // The first answer wins, however many times the owner taps.
      expect(s.client.answer(pending, once), isFalse);
      expect(s.client.answer(pending, deny), isFalse);
      await s.clock.settle();
      expect(replies(s), [approvedWith(token)]);
      expect(s.state.requests, isEmpty);
      expect(
        s.state.ended.single.resolution,
        isA<ClientAnswer>()
            .having((r) => r.clientId, 'clientId', thisClient)
            .having((r) => r.answer, 'answer', RequestAnswerKnown.approveOnce),
      );
    });

    test('does not approve with a read from before the state was read again, '
        'but still refuses', () async {
      final s = await reads([pending]);
      expect(s.state.details, contains(pending));
      s.service
        ..refuseNext(_invalid, ReadRequest)
        ..dropConnections();
      await s.clock.advance(500);
      expect(s.state.status, ConnectionStatus.live);
      expect(s.state.fadedDetails, contains(pending));
      expect(s.client.answer(pending, once), isFalse);
      expect(s.client.answer(pending, deny), isTrue);
      await s.clock.settle();
      expect(replies(s), [isA<RequestReplyDeny>()]);
    });

    test('does not approve while disconnected, and approves later only with a '
        'read of the new connection', () async {
      final s = await reads([pending]);
      final old = s.state.details[pending]?.approvalToken;
      s.service.dropConnections();
      expect(s.client.answer(pending, once), isFalse);
      expect(s.state.fadedDetails, contains(pending)); // still on screen
      await s.clock.advance(500);
      expect(replies(s), isEmpty);
      final token = s.state.details[pending]?.approvalToken;
      expect(token, isNot(old));
      expect(s.client.answer(pending, once), isTrue);
      await s.clock.settle();
      expect(replies(s), [approvedWith(token)]);
    });

    test('keeps a refusal made while disconnected, which changes nothing when '
        'the request ended meanwhile', () async {
      Future<Setup> refuse(void Function(FakeService service) meanwhile) async {
        final s = await reads([pending]);
        s.service.dropConnections();
        expect(s.client.answer(pending, deny), isTrue);
        meanwhile(s.service);
        await s.clock.advance(500);
        return s;
      }

      final kept = await refuse((_) {});
      expect(
        kept.state.ended.single.resolution,
        isA<ClientAnswer>().having(
          (r) => r.answer,
          'answer',
          RequestAnswerKnown.deny,
        ),
      );
      final late = await refuse(
        (service) => service.resolve(
          pending,
          const ClientAnswer(
            clientId: ClientId('client-of-the-phone'),
            answer: RequestAnswerKnown.approveOnce,
          ),
        ),
      );
      // The service refused it: the request ended once, and this client does not claim the refusal did it.
      expect(replies(late), hasLength(1));
      expect(late.state.ended.single.resolution, isNull);
    });

    test('ignores an approval of another request right after an answer, and '
        'again right after the answered one leaves', () async {
      final s = await reads([pending, access], seed: requestsSpace());
      // The service takes its time: the answered request leaves later than the first tap.
      s.service.refuseNext(_busy, AnswerBotRequest);
      expect(s.client.answer(pending, once), isTrue);
      expect(s.client.answer(access, once), isFalse);
      await s.clock.advance(answerGuardMs);
      expect(s.state.requests.any((r) => r.requestId == pending), isFalse);
      expect(s.client.answer(access, once), isFalse);
      await s.clock.advance(answerGuardMs - 1);
      expect(s.client.answer(access, PlainChoice.approveForSession), isFalse);
      await s.clock.advance(1);
      expect(s.client.answer(access, once), isTrue);
    });

    test('ignores a refusal of another request right after an answer too, and '
        'takes it a moment later', () async {
      final s = await reads([pending, access, labels], seed: requestsSpace());
      expect(s.client.answer(pending, deny), isTrue);
      expect(s.client.answer(access, deny), isFalse);
      expect(s.client.answer(access, const OwnNote('No')), isFalse);
      expect(s.client.answer(access, PlainChoice.cancelTask), isFalse);
      expect(s.client.answer(labels, PlainChoice.dismiss), isFalse);
      await s.clock.advance(answerGuardMs);
      expect(s.client.answer(access, deny), isTrue);
      await s.clock.settle();
      expect(
        [for (final c in s.service.received<AnswerBotRequest>()) c.requestId],
        [pending, access],
      );
    });

    test('ignores an answer to another request that was pressed inside that '
        'time, though it hears of it after', () async {
      final s = await reads([pending, access], seed: requestsSpace());
      expect(s.client.answer(pending, deny), isTrue);
      await s.clock.settle(); // it left, and the time counts from here too
      final until = s.client.clock() + answerGuardMs;
      await s.clock.advance(answerGuardMs + 30);
      expect(s.client.answer(access, once, pressedAt: until - 12), isFalse);
      expect(s.client.answer(access, once, pressedAt: until), isTrue);
    });

    test('with an answer that does not say when it was pressed, waits for the '
        'time and for its timer', () async {
      var ahead = 0;
      final service = FakeService(requestsSpace());
      final clock = Clock();
      final client = FoldClient(
        service,
        setTimer: clock.setTimer,
        now: () => clock.now() + ahead,
      )..start();
      addTearDown(client.stop);
      [pending, access].forEach(client.showRequest);
      await clock.settle();
      expect(client.answer(pending, deny), isTrue);
      await clock.settle();
      // A busy app: the time is over, and its timer did not run yet.
      ahead = answerGuardMs + 100;
      expect(client.answer(access, deny), isFalse);
      ahead = -100; // and a timer that ran a little early
      await clock.advance(answerGuardMs);
      expect(client.answer(access, deny), isFalse);
      ahead = 0;
      expect(client.answer(access, deny), isTrue);
    });

    test('reads at most a few whole requests at a time, and the others as '
        'those arrive', () async {
      final requests = [
        for (var i = 0; i < 11; i++)
          aRequest(
            'request-$i',
            channel: bentoTalk.value,
            bot: bento.value,
            detail: listCommand,
          ),
      ];
      final service = FakeService(awaySpace(requests: requests));
      final waiting = <String>[];
      late void Function(String text) deliver;
      final clock = Clock();
      final client = FoldClient(
        _Transport((handlers, abort) {
          deliver = handlers.frame;
          return service.connect(
            TransportHandlers(
              frame: (text) => text.contains('"requestRead"')
                  ? waiting.add(text)
                  : handlers.frame(text),
              closed: handlers.closed,
            ),
            abort,
          );
        }),
        setTimer: clock.setTimer,
      )..start();
      addTearDown(client.stop);
      await clock.settle();
      for (final request in requests) {
        client.showRequest(request.requestId);
      }
      await clock.settle();
      expect(requestReads, 4);
      expect(service.received<ReadRequest>(), hasLength(4));
      while (waiting.isNotEmpty) {
        deliver(waiting.removeAt(0));
        await clock.settle();
        expect(waiting.length, lessThanOrEqualTo(4));
      }
      expect(client.state.details, hasLength(11));
    });

    test('refuses with no token', () async {
      final s = await reads([pending]);
      s.client.answer(pending, const OwnNote('Not now'));
      await s.clock.settle();
      expect(replies(s), [
        isA<DenialNote>().having((r) => r.note, 'note', 'Not now'),
      ]);
    });

    test('offers only what the request offers, and never an approval of a kind '
        'it does not know', () async {
      final s = await reads([newKind, pending, labels], seed: requestsSpace());
      expect(s.client.answer(newKind, once), isFalse);
      expect(s.client.answer(pending, PlainChoice.dismiss), isFalse);
      expect(s.client.answer(pending, const OwnReplies([])), isFalse);
      expect(s.client.answer(labels, once), isFalse);
      expect(
        s.client.answer(const BotRequestId('request-of-nobody'), deny),
        isFalse,
      );
      expect(s.client.answer(newKind, deny), isTrue);
      await s.clock.settle();
      expect(replies(s), hasLength(1));
    });

    test("sends the owner's answers to a bot's questions", () async {
      final s = await reads([labels], seed: requestsSpace());
      const answers = [
        QuestionReply(chosen: ['bug'], ownWords: 'and mine'),
      ];
      expect(s.client.answer(labels, const OwnReplies(answers)), isTrue);
      await s.clock.settle();
      final sent = (replies(s).single as Replies).replies.single;
      expect(sent.chosen, ['bug']);
      expect(sent.ownWords, 'and mine');
      expect(s.state.requests.any((r) => r.requestId == labels), isFalse);
    });

    test('reads the request again when the service cannot tie the approval to '
        'a read', () async {
      final s = await reads([pending]);
      s.service.refuseNext(CommandRejectionKnown.notShown);
      s.client.answer(pending, once);
      await s.clock.settle();
      expect(
        s.state.answers[pending]?.status,
        _failed(CommandRejectionKnown.notShown),
      );
      expect(s.service.received<ReadRequest>(), hasLength(2));
      expect(s.client.answer(pending, once), isTrue);
      await s.clock.settle();
      expect(s.state.requests, isEmpty);
    });

    test("says how a request ended when the answer's own answer was lost with "
        'the connection', () async {
      final s = await reads([pending]);
      // The connection drops before the event and the reply: the state read only says it is gone.
      s.client.answer(pending, once);
      s.service
        ..loseNextReply()
        ..resolve(pending, const ResolutionWithdrawn())
        ..dropConnections();
      await s.clock.advance(500);
      expect(s.state.ended.single.resolution, isNull);
      expect(s.state.answers, isEmpty);
    });

    test('keeps the reason a request could not be read, and reads it again '
        'only when asked', () async {
      final s = await setUpClient();
      s.service.refuseNext(_invalid, ReadRequest);
      s.client.showRequest(pending);
      await s.clock.advance(60000);
      expect(s.state.requestRefusals[pending], const Rejected(_invalid));
      expect(s.service.received<ReadRequest>(), hasLength(1));
      s.client.readRequest(pending);
      await s.clock.settle();
      expect(s.state.details, contains(pending));
    });
  });

  group('history', () {
    test('reads older pages one at a time, until there are none', () async {
      final s = await setUpClient();
      s.client.show(coralTalk);
      await s.clock.settle();
      expect(s.texts(coralTalk), hasLength(pageSize));
      s.client
        ..readOlder(coralTalk)
        ..readOlder(coralTalk);
      await s.clock.settle();
      expect(s.service.received<ReadMessages>(), hasLength(2));
      s.client.readOlder(coralTalk);
      await s.clock.settle();
      expect(s.texts(coralTalk), s.service.texts(coralTalk));
      expect(s.state.histories[coralTalk]?.hasOlder, isFalse);
      s.client.readOlder(coralTalk);
      await s.clock.settle();
      expect(s.service.received<ReadMessages>(), hasLength(3));
    });

    test(
      'brings back after a reconnect everything that was on screen',
      () async {
        final s = await setUpClient();
        s.client.show(coralTalk);
        await s.clock.settle();
        s.client.readOlder(coralTalk);
        await s.clock.settle();
        final before = s.texts(coralTalk);
        s.service.dropConnections();
        await s.clock.advance(500);
        expect(s.texts(coralTalk), before);
        expect(s.state.faded, isEmpty);
      },
    );

    test(
      'does not ask again on its own for a page the service refused',
      () async {
        final s = await setUpClient();
        s.service.refuseNext(CommandRejectionKnown.notFound, ReadMessages);
        s.client.show(bentoTalk);
        await s.clock.advance(60000);
        expect(
          s.state.pageRefusals[bentoTalk],
          const Rejected(CommandRejectionKnown.notFound),
        );
        expect(s.service.received<ReadMessages>(), hasLength(1));
        s.client.readOlder(bentoTalk);
        await s.clock.settle();
        expect(s.state.histories, contains(bentoTalk));
      },
    );

    test('marks read up to a message once, also while the service still counts '
        'unread messages', () async {
      final s = await setUpClient();
      s.client.show(bentoTalk);
      await s.clock.settle();
      final first = s.messages()!.first.messageId;
      s.client.markRead(bentoTalk, first);
      await s.clock.settle();
      s.service.emit(
        const UnreadChanged(channelId: bentoTalk, unread: 2, readUpTo: null),
      );
      await s.clock.settle();
      s.client.markRead(bentoTalk, first);
      await s.clock.settle();
      expect(s.service.received<MarkRead>(), hasLength(1));
    });

    test('marks read what the owner saw, one command at a time, and only the '
        'newest', () async {
      final s = await setUpClient();
      s.client.show(bentoTalk);
      await s.clock.settle();
      final ids = [for (final m in s.messages()!) m.messageId];
      for (final id in [...ids, ids.last]) {
        s.client.markRead(bentoTalk, id);
      }
      await s.clock.settle();
      expect(
        [for (final m in s.service.received<MarkRead>()) m.upTo],
        [ids.first, ids.last],
      );
      final talk = s.state.channels.first;
      expect((talk.unread, talk.readUpTo), (0, ids.last));
      s.client.markRead(bentoTalk, ids[1]); // nothing is unread
      await s.clock.settle();
      expect(s.service.received<MarkRead>(), hasLength(2));
    });
  });

  group('lost events', () {
    test('reads the newest page again when a piece of a message is '
        'missing', () async {
      final s = await setUpClient();
      s.client.show(bentoTalk);
      await s.clock.settle();
      const id = MessageId('m-stream');
      s.service
        ..emit(
          MessageCreated(
            message: aMessage(
              id.value,
              channel: bentoTalk.value,
              bot: bento.value,
              text: '',
              state: MessageStateKnown.writing,
            ),
          ),
        )
        ..lose(
          const MessageAppended(
            messageId: id,
            channelId: bentoTalk,
            offset: 0,
            text: 'One ',
          ),
        )
        ..emit(
          const MessageAppended(
            messageId: id,
            channelId: bentoTalk,
            offset: 4,
            text: 'two',
          ),
        );
      await s.clock.settle();
      expect(s.texts()!.last, 'One two');
      expect(s.service.received<ReadMessages>(), hasLength(2));
      expect(s.service.received<CommandReadState>(), hasLength(1));
      s.service.emit(
        const MessageFinished(messageId: id, channelId: bentoTalk, length: 7),
      );
      await s.clock.settle();
      expect(s.messages()!.last.state, MessageStateKnown.complete);
    });

    test('bounds the reads however many events name what it does not '
        'hold', () async {
      final s = await setUpClient();
      for (var i = 0; i < 40; i++) {
        s.service.emit(
          const BotActivityChanged(
            botId: BotId('bot-ghost'),
            activity: BotActivityKnown.idle,
          ),
        );
        await s.clock.settle();
      }
      expect(s.service.received<CommandReadState>(), hasLength(1 + rereads));
      expect(s.state.status, ConnectionStatus.live);
      expect(s.state.owed.state, isTrue);
      await s.clock.advance(rereadRefillMs);
      expect(s.service.received<CommandReadState>(), hasLength(2 + rereads));
      expect(s.state.owed.state, isFalse);
    });
  });

  test('publishing tells the screen once of events that arrive together, and '
      'at once of what the owner does', () async {
    final s = await setUpClient();
    await s.clock.advance(1000);
    var heard = 0;
    var woken = 0;
    s.client.listen(() => heard++);
    s.client.slices.bot(bento).addListener(() => woken++);
    for (var i = 0; i < 101; i++) {
      s.service.emit(
        BotActivityChanged(
          botId: bento,
          activity: i.isEven ? BotActivityKnown.working : BotActivityKnown.idle,
        ),
      );
    }
    await s.clock.settle();
    expect((heard, woken), (0, 0));
    await s.clock.advance(publishEveryMs);
    expect((heard, woken), (1, 1));
    s.client.postMessage(bentoTalk, 'Hi');
    expect(heard, greaterThan(1));
  });

  group("the owner's devices", _devices);
}

void _devices() {
  const a = ClientId('client-a');
  const b = ClientId('client-b');
  Device device(ClientId id, String name, {ClientId? addedBy}) => Device(
    clientId: id,
    name: name,
    addedAt: const Timestamp('2026-12-01T10:00:00Z'),
    lastSeenAt: const Timestamp('2026-12-01T10:00:00Z'),
    way: DeviceWayKnown.network,
    noticed: id != b,
    addedBy: addedBy,
  );
  final devices = [
    device(thisClient, 'This one'),
    device(a, 'Old phone'),
    device(b, 'Tablet', addedBy: a),
  ];
  Future<Setup> open({int version = 4, KeptText? removed}) => setUpClient(
    seed: awaySpace(devices: devices),
    version: version,
    removed: removed,
  );
  List<Type> sent(Setup s) => [
    for (final CommandEnvelope(:command) in s.service.commands)
      if (command is RemoveDevice ||
          command is NoticeDevice ||
          command is CommandMakeDeviceLink ||
          command is EndDeviceLink)
        command.runtimeType,
  ];
  String note({ClientId id = a, bool looked = false}) => jsonEncode([
    {
      'clientId': id.value,
      'name': 'Old phone',
      'letIn': [b.value],
      'looked': looked,
    },
  ]);

  test('are asked for nothing of a service older than them', () async {
    final s = await open(version: 3);
    s.client
      ..removeDevice(a)
      ..noticeDevice(b)
      ..askForLink()
      ..endLink();
    expect((s.state.devices, s.state.link), (null, null));
    expect(sent(s), isEmpty);
  });

  test('are removed once, and what was noted is kept until the owner '
      'looked', () async {
    final kept = <String?>[];
    final s = await open(
      removed: KeptText(read: () => null, write: kept.add),
    );
    s.client
      ..removeDevice(a)
      ..removeDevice(a);
    expect(kept, [note()]); // before the service hears of it
    await s.clock.settle();
    expect(sent(s), [RemoveDevice]);
    expect(s.state.devices!.map((d) => d.clientId), [thisClient, b]);
    expect(s.state.removals, isEmpty);
    expect(s.state.removed, hasLength(1));
    s.client.keepRest();
    // It goes on saying who let B in.
    expect(s.state.removed.single.looked, isTrue);
    expect(kept.last, note(looked: true));
    s.client.removeDevice(b);
    await s.clock.settle();
    expect(s.state.removed, isEmpty);
    expect(kept.last, isNull);
  });

  test('on their way out keep their note when the owner keeps who others let '
      'in', () async {
    final s = await open();
    s.client
      ..removeDevice(a)
      ..keepRest();
    expect(s.state.removed.single.looked, isFalse);
    await s.clock.settle();
    expect(s.state.removed.single.looked, isFalse);
    expect(s.state.removed.single.letIn, [b]);
  });

  test('noted by another window of the app are noted here, and are not written '
      'back', () {
    String? kept;
    late void Function() changed;
    final written = <String?>[];
    final client = FoldClient(
      FakeService(awaySpace(devices: devices)),
      removed: KeptText(
        read: () => kept,
        write: written.add,
        watch: (told) => changed = told,
      ),
    );
    addTearDown(client.stop);
    var heard = 0;
    client.listen(() => heard++);
    kept = note(id: const ClientId('client-gone'), looked: true);
    changed();
    expect(client.state.removed.single.clientId.value, 'client-gone');
    expect(heard, 1);
    expect(written, isEmpty);
  });

  test('noted before the app started again are still to look at', () async {
    KeptText holding(String text) => KeptText(read: () => text, write: (_) {});
    final gone = await open(
      removed: holding(note(id: const ClientId('client-gone'))),
    );
    expect(gone.state.removed.single.clientId.value, 'client-gone');
    final still = await open(removed: holding(note()));
    expect(still.state.removed, isEmpty);
  });

  test('are not removed without a connection, and not later either', () async {
    final s = await open();
    s.service
      ..refuseConnections(refuse: true)
      ..dropConnections();
    s.client.removeDevice(a);
    expect(s.state.removals[a], _noAnswer);
    s.service.refuseConnections(refuse: false);
    await s.clock.advance(reconnectMaxMs);
    expect(s.state.status, ConnectionStatus.live);
    expect(sent(s), isEmpty);
    expect(s.state.devices, hasLength(3));
    s.client.forgetRemoval(a);
    expect(s.state.removals, isEmpty);
  });

  test('whose removal got no answer are told by the next list', () async {
    final s = await open();
    s.service.goSilent(silent: true);
    s.client.removeDevice(a);
    await s.clock.settle();
    s.service
      ..goSilent(silent: false)
      ..dropConnections();
    expect(s.state.removals[a], const Unsure());
    await s.clock.advance(reconnectFirstMs);
    expect(s.state.removals[a], _noAnswer);
    expect(sent(s), isEmpty);
  });

  test('are shut out by their own removal', () async {
    final s = await open();
    s.client.removeDevice(thisClient);
    await s.clock.settle();
    final entry = s.state.entry! as EntryBarred;
    expect(entry.why, const BarredByService(EntryRefusalKnown.deviceRemoved));
    expect(entry.others, isTrue);
    expect(s.state.devices, isNull);
  });

  test('are noticed once', () async {
    final s = await open();
    s.client
      ..noticeDevice(b)
      ..noticeDevice(b)
      ..noticeDevice(a);
    await s.clock.settle();
    expect(sent(s), [NoticeDevice]);
    expect(newcomers(s.state), isEmpty);
  });

  group('come in by a link', () {
    LinkOpen openLink(Setup s) => s.state.link! as LinkOpen;
    LinkEnding ending(Setup s) => (s.state.link! as LinkEnded).ending;

    test('made once, open until its time is over, and used by one', () async {
      final s = await open();
      s.client
        ..askForLink()
        ..askForLink();
      await s.clock.settle();
      s.client.askForLink();
      expect(sent(s), [CommandMakeDeviceLink]);
      expect(openLink(s).endsAt, s.clock.now() + linkLastsMs);
      expect('${s.state.link}', isNot(contains('LinkOf')));
      final id = s.service.letIn('New phone');
      await s.clock.advance(100);
      expect(
        ending(s),
        isA<LinkUsed>()
            .having((e) => e.clientId, 'clientId', id)
            .having((e) => e.again, 'again', isFalse),
      );
      expect(newcomers(s.state).map((d) => d.clientId), [b, id]);
    });

    test('whose code is gone at its time, whether or not the service says '
        'so', () async {
      final s = await open();
      s.client.askForLink();
      await s.clock.settle();
      s.service.goSilent(silent: true);
      await s.clock.advance(linkLastsMs);
      expect(s.state.link, isA<LinkEnded>());
    });

    test('whose code is gone when the owner ends it, and when the client '
        'stops', () async {
      final s = await open();
      s.client.askForLink();
      await s.clock.settle();
      s.client.leaveLink(); // they come back to it
      expect(s.state.link, isA<LinkOpen>());
      s.client
        ..endLink()
        ..endLink();
      expect(s.state.link, isA<LinkOpen>());
      await s.clock.advance(100);
      expect(sent(s), [CommandMakeDeviceLink, EndDeviceLink]);
      expect(ending(s), LinkOver.cancelledHere);
      s.client
        ..leaveLink()
        ..askForLink();
      await s.clock.settle();
      expect(s.state.link, isA<LinkOpen>());
      s.client.stop();
      expect(s.state.link, isNull);
    });

    test('that is not cancelled without a connection, and not later '
        'either', () async {
      final s = await open();
      s.client.askForLink();
      await s.clock.settle();
      s.service
        ..refuseConnections(refuse: true)
        ..dropConnections();
      s.client.endLink();
      expect(openLink(s).cancel, _noAnswer);
      s.service.refuseConnections(refuse: false);
      await s.clock.advance(reconnectMaxMs);
      expect(s.state.status, ConnectionStatus.live);
      expect(sent(s), [CommandMakeDeviceLink]);
      expect(openLink(s).cancel, _noAnswer);
      s.client.leaveLink();
      expect(openLink(s).cancel, isNull); // over for who comes back to it
    });

    test('that a service busy to the end does not cancel stands, and its time '
        'runs on', () async {
      final s = await open();
      s.client.askForLink();
      await s.clock.settle();
      for (var i = 0; i < busyTries; i++) {
        s.service.refuseNext(_busy, EndDeviceLink);
      }
      s.client.endLink();
      await s.clock.advance(60000);
      expect(sent(s).where((t) => t == EndDeviceLink), hasLength(busyTries));
      expect(openLink(s).cancel, _failed(_busy));
      await s.clock.advance(linkLastsMs);
      expect(s.state.link, isA<LinkEnded>());
    });

    test('that is ended when it comes to an owner who left', () async {
      final s = await open();
      s.client
        ..askForLink()
        ..leaveLink();
      await s.clock.settle();
      expect(sent(s), [CommandMakeDeviceLink, EndDeviceLink]);
      expect(s.state.link, isNull);
    });

    test('asked again while the service is busy, and only while the owner '
        'waits', () async {
      final s = await open();
      s.service.refuseNext(_busy, CommandMakeDeviceLink);
      s.client.askForLink();
      await s.clock.advance(1000);
      expect(sent(s), [CommandMakeDeviceLink, CommandMakeDeviceLink]);
      expect(s.state.link, isA<LinkOpen>());
      s.service
        ..letIn('Another')
        ..refuseNext(_busy, CommandMakeDeviceLink);
      await s.clock.advance(100);
      s.client
        ..askForLink()
        ..leaveLink();
      await s.clock.advance(10000);
      expect(sent(s), hasLength(3));
      expect(s.state.link, isNull);
      expect(s.state.pending, isEmpty);
    });

    test('that the service or the network does not give', () async {
      final s = await open();
      s.service.refuseNext(
        CommandRejectionKnown.tooManyDevices,
        CommandMakeDeviceLink,
      );
      s.client.askForLink();
      await s.clock.settle();
      Reason reason() => (s.state.link! as LinkFailed).reason;
      expect(reason(), const Rejected(CommandRejectionKnown.tooManyDevices));
      s.service
        ..refuseConnections(refuse: true)
        ..dropConnections();
      s.client.askForLink();
      expect(reason(), Unheard.noAnswer);
    });
  });
}
