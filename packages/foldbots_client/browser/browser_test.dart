// The half of the package that only a browser runs: its socket, its `fetch`, and the key it keeps.
@TestOn('browser')
library;

import 'dart:async';
import 'dart:convert';

import 'package:foldbots_client/browser.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:test/test.dart';

void main() {
  late Map<Object?, Object?> servers;
  late StreamIterator<Object?> said;
  late void Function() askWhatTheyHeard;
  late DeviceCredential credential;
  const store = BrowserCredentialStore();

  Future<Map<Object?, Object?>> next() async {
    expect(await said.moveNext(), isTrue);
    return said.current! as Map<Object?, Object?>;
  }

  Future<Map<Object?, Object?>> heard() {
    askWhatTheyHeard();
    return next();
  }

  Uri at(String server) => Uri.parse(servers[server]! as String);

  setUp(() async {
    final channel = spawnHybridUri('servers.dart');
    said = StreamIterator(channel.stream);
    askWhatTheyHeard = () => channel.sink.add('heard');
    addTearDown(channel.sink.close);
    servers = await next();
    credential = await DeviceCredential.open(store, at('socket'));
  });

  group('the key of a browser', () {
    test('is the first that was offered, also to a tab that opens at the same '
        'time or later', () async {
      final offered = [
        for (final letter in ['A', 'B', 'C']) ClientKey(letter * 43),
      ];
      final settled = await Future.wait([
        for (final key in offered)
          store.settle(httpOf(at('socket')).origin, key),
      ]);
      expect(settled.toSet(), {credential.key});
      expect(offered, isNot(contains(credential.key)));
      final later = await DeviceCredential.open(store, at('socket'));
      expect(later.key, credential.key);
    });

    test(
      'is another for a service that did not give the page, and none is shown '
      'the key of the other',
      () async {
        final page = await DeviceCredential.open(store, Uri.base);
        expect(page.key, isNot(credential.key));
        expect((await DeviceCredential.open(store, Uri.base)).key, page.key);
        expect(
          () => webSocketTransport(at('socket'), page),
          throwsArgumentError,
        );
      },
    );

    test('comes with no token: that is in a cookie that no script '
        'reads', () async {
      expect(await store.readToken(Uri.base.origin), isNull);
      await expectLater(
        store.writeToken(Uri.base.origin, DeviceToken('t' * 43)),
        throwsStateError,
      );
    });
  });

  group('the socket', () {
    late List<String> frames;
    late Completer<String> closed;
    Future<Connection> connect([Abort? abort]) {
      frames = [];
      closed = Completer();
      return webSocketTransport(at('socket'), credential).connect(
        TransportHandlers(frame: frames.add, closed: closed.complete),
        abort ?? Abort(),
      );
    }

    test('offers the key, carries text both ways, and says why it '
        'ended', () async {
      final connection = await connect();
      expect(await next(), {'key': credential.key.value});
      connection.send('olá');
      connection.send('close');
      expect(await closed.future, 'goingAway');
      expect(frames, ['heard olá']);
    });

    test('ends over bytes, which the contract never sends', () async {
      final connection = await connect();
      await next();
      connection.send('binary');
      expect(await closed.future, '');
      expect(await next(), {'closed': true});
      expect(frames, isEmpty);
    });

    test('says nothing once this side ended it', () async {
      final connection = await connect();
      await next();
      connection.close();
      expect(await next(), {'closed': true});
      connection.send('late');
      await Future<void>.delayed(const Duration(milliseconds: 50));
      expect(closed.isCompleted, isFalse);
    });

    test('that nobody answers is given up when told to', () async {
      final abort = Abort();
      final connecting = webSocketTransport(
        at('silent'),
        await DeviceCredential.open(store, at('silent')),
      ).connect(TransportHandlers(frame: (_) {}, closed: (_) {}), abort);
      final failed = expectLater(connecting, throwsStateError);
      abort.give();
      await failed;
    });
  });

  group('the door', () {
    test('posts what it is given as JSON, and gives the answer', () async {
      final answer = await httpDoor(at('door'))
          .post(DoorPath.pair, '{"name":"Telefone é"}', abort: Abort());
      expect((answer.status, answer.body), (200, '{"a":"é"}'));
      expect((await heard())['door'], [
        ['/pair', 'application/json', null, '{"name":"Telefone é"}'],
      ]);
    });

    test('gives the bytes of a file as they are', () async {
      final answer = await httpDoor(at('door')).file('{}', abort: Abort());
      expect(answer.status, 200);
      expect(answer.bytes, utf8.encode('{"a":"é"}'));
      expect((await heard())['door'], [
        ['/file', 'application/json', null, '{}'],
      ]);
    });

    test('follows no redirect, which would take the code elsewhere', () async {
      await expectLater(
        httpDoor(at('redirects'))
            .post(DoorPath.pair, '{"code":"x"}', abort: Abort()),
        throwsA(anything),
      );
      expect((await heard())['elsewhere'], 0);
    });

    test('that nobody answers is given up when told to', () async {
      final abort = Abort();
      final failed = expectLater(
        httpDoor(at('silent')).post(DoorPath.session, '{}', abort: abort),
        throwsA(anything),
      );
      abort.give();
      await failed;
    });
  });

  // WebAssembly once had no code for this: the timer threw, and the page stayed as it was for ever.
  test('a client that nobody answers in time says so and tries '
      'again', () async {
    final silent = await DeviceCredential.open(store, at('silent'));
    var waits = 0;
    final client = FoldClient(
      webSocketTransport(at('silent'), silent),
      setTimer: (run, ms) {
        if (ms == connectTimeoutMs) waits++;
        return Timer(Duration(milliseconds: ms ~/ 100), run).cancel;
      },
    )..start();
    addTearDown(client.stop);
    await Future<void>.delayed(const Duration(seconds: 1));
    expect(waits, greaterThan(1));
  });

  test('two that must not use a link at once take turns, and a failure of one '
      'holds back no other', () async {
    final order = <String>[];
    Future<void> turn(String name, {bool fails = false}) =>
        oneTabAtATime(() async {
          order.add('$name in');
          await Future<void>.delayed(const Duration(milliseconds: 20));
          order.add('$name out');
          if (fails) throw StateError(name);
        });
    final first = expectLater(turn('a', fails: true), throwsStateError);
    await Future.wait([first, turn('b')]);
    expect(order, ['a in', 'a out', 'b in', 'b out']);
  });
}
