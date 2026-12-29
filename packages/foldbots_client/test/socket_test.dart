// The real client over real sockets, on 127.0.0.1: the recorded sequences played by a server, then
// the stand-in service behind a server that misbehaves on purpose. The port of
// apps/web/src/core/socket.test.ts.
@Timeout(Duration(seconds: 30))
library;

import 'dart:async';
import 'dart:convert';
import 'dart:io'
    show
        HttpClient,
        HttpClientRequest,
        HttpException,
        HttpOverrides,
        IOOverrides,
        Socket;

import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart' show aBot, aMessage;
import 'package:test/test.dart';

import 'support/clock.dart';
import 'support/door.dart' show fakeCode, refusedBody;
import 'support/scenario.dart';
import 'support/sequences.dart';
import 'support/service.dart';
import 'support/socket_server.dart';

/// The client's waits run this much faster. Its timeouts keep their length: a slow machine is not a
/// lost connection.
const _speed = 50;
const _policy = 1008;
bool _isPatient(int ms) =>
    ms == connectTimeoutMs || ms == replyTimeoutMs || ms == giveUpAfterMs;
final _key = ClientKey('k' * 22);

Cancel _hurried(void Function() run, int ms) => Timer(
  Duration(milliseconds: _isPatient(ms) ? ms : ms ~/ _speed),
  run,
).cancel;

/// Runs [check] until it no longer fails. A loaded machine is slow and not wrong.
Future<void> _until(void Function() check) async {
  final waited = Stopwatch()..start();
  for (;;) {
    try {
      check();
      return;
    } on Object {
      if (waited.elapsed > const Duration(seconds: 10)) rethrow;
    }
    await Future<void>.delayed(const Duration(milliseconds: 5));
  }
}

final class _Counted implements Transport {
  _Counted(this._transport);
  final Transport _transport;
  int frames = 0;
  @override
  Future<Connection> connect(TransportHandlers handlers, Abort abort) =>
      _transport.connect(
        TransportHandlers(
          frame: (text) {
            handlers.frame(text);
            frames++;
          },
          closed: handlers.closed,
        ),
        abort,
      );
}

/// Hears what is asked of it, and goes nowhere.
final class _Asked implements HttpClient {
  final urls = <Uri>[];
  @override
  Future<HttpClientRequest> openUrl(String method, Uri url) async {
    urls.add(url);
    throw const HttpException('no network here');
  }

  @override
  Object? noSuchMethod(Invocation invocation) => null;
}

Future<SocketServer> _serve(
  ConnectionHandlers Function(ServerConnection connection) onConnection,
) async {
  final server = await SocketServer.serve(onConnection);
  addTearDown(server.close);
  return server;
}

Transport _to(Uri address, [ClientKey? key]) =>
    webSocketTransport(address, DeviceCredential.ofKey(key ?? _key));

(FoldClient, _Counted) _start(Uri address, {SetTimer setTimer = _hurried}) {
  final counted = _Counted(_to(address));
  final client = FoldClient(counted, setTimer: setTimer);
  addTearDown(client.stop);
  client.start();
  return (client, counted);
}

void main() {
  group('the recorded sequences over a socket:', () {
    for (final MapEntry(key: name, value: sequence) in sequences().entries) {
      test(
        '$name: the client sends each command of it, and ends in its '
        'recorded state',
        () => _replays(name, sequence),
      );
    }
  });

  group('a service that misbehaves', _misbehaves);

  group('a server that takes the connection and never answers', () {
    test('holds one socket at most however often the client tries, and none '
        'once it stopped', () async {
      final server = await SilentServer.serve();
      addTearDown(server.close);
      final client = FoldClient(
        _to(server.address),
        setTimer: (run, ms) => Timer(
          Duration(milliseconds: ms == connectTimeoutMs ? 50 : 10),
          run,
        ).cancel,
      );
      addTearDown(client.stop);
      client.start();
      await _until(() => expect(server.accepted, greaterThanOrEqualTo(5)));
      await _until(() => expect(server.open, lessThanOrEqualTo(1)));
      await _until(
        () => expect(server.open, 1),
      ); // stopped in the middle of a handshake
      client.stop();
      await _until(() => expect(server.open, 0));
    });
  });

  group('the bytes of a file', () {
    Future<FileAnswer> asked(DoorServer server) {
      addTearDown(server.close);
      return httpDoor(server.address)
          .file('{}', token: DeviceToken('t' * 43), abort: Abort());
    }

    test('come as they are, by POST and with the token', () async {
      final server = await DoorServer.serve(200, body: 'é');
      final answer = await asked(server);
      expect(answer.status, 200);
      expect(answer.bytes, [0xc3, 0xa9]);
      final heard = server.heard.single;
      expect((heard.method, heard.path), ('POST', '/file'));
      expect(heard.authorization, 'Bearer ${'t' * 43}');
    });

    test('are dropped when they are more than a file has, or another place is '
        'named', () async {
      final long = await DoorServer.serve(200, body: 'x' * (fileBytesMax + 1));
      await expectLater(asked(long), throwsA(isA<HttpException>()));
      final other = await DoorServer.serve(200);
      addTearDown(other.close);
      final leads = await DoorServer.serve(
        307,
        redirectsTo: other.address.replace(scheme: 'http', path: '/file'),
      );
      await expectLater(asked(leads), throwsA(isA<HttpException>()));
      expect(other.heard, isEmpty);
    });
  });

  group('of two services', () {
    final token = DeviceToken('t' * 43);

    Future<DoorServer> serve() async {
      final server = await DoorServer.serve(
        401,
        body: refusedBody('notPaired'),
      );
      addTearDown(server.close);
      return server;
    }

    test('the one of a new link hears nothing of what lets the device into the '
        'other', () async {
      final [home, other] = [await serve(), await serve()];
      final store = MemoryCredentialStore();
      final paired = await DeviceCredential.open(store, home.address);
      await paired.keep(token);

      final link = readPairingLink(
        '${httpOf(other.address).origin}/pair#$fakeCode',
      )!;
      final address = serviceAddress(['/'], link.service)!;
      final credential = await DeviceCredential.open(store, address);
      final client = FoldClient(
        webSocketTransport(address, credential),
        entry: EntryOptions(
          door: httpDoor(address),
          credential: credential,
          name: 'Phone',
          link: link.link,
        ),
      );
      addTearDown(client.stop);
      client.start();
      await _until(() => expect(client.state.entry, isA<EntryNaming>()));
      client.enter('Phone');
      await _until(() => expect(client.state.entry, isA<EntryBarred>()));
      await expectLater(
        webSocketTransport(
          address,
          credential,
        ).connect(TransportHandlers(frame: (_) {}, closed: (_) {}), Abort()),
        throwsA(anything),
      );
      expect(other.heard.map((h) => h.path), contains('/pair'));
      expect(other.heard.map((h) => h.authorization), everyElement(isNull));
      final all = '${other.heard}';
      expect(all, contains(credential.key.value));
      expect(all, isNot(contains(paired.key.value)));
      expect(all, isNot(contains(token.value)));
      expect(home.heard, isEmpty);
    });

    test('neither is shown the credential of the other, however the app puts '
        'them together', () async {
      final [home, other] = [await serve(), await serve()];
      final paired = await DeviceCredential.open(
        MemoryCredentialStore(),
        home.address,
      );
      await paired.keep(token);
      expect(
        () => webSocketTransport(other.address, paired),
        throwsArgumentError,
      );
      expect(
        () => FoldClient(
          webSocketTransport(home.address, paired),
          entry: EntryOptions(
            door: httpDoor(other.address),
            credential: paired,
            name: 'Phone',
          ),
        ),
        throwsArgumentError,
      );
      expect(other.heard, isEmpty);
    });
  });

  test('another computer hears nothing over a connection that is not '
      'encrypted', () async {
    final server = await DoorServer.serve(200);
    addTearDown(server.close);
    // It leads to this computer, by a name that is not among its own.
    final address = server.address.replace(host: '0.0.0.0');
    final credential = await DeviceCredential.open(
      MemoryCredentialStore(),
      address,
    );
    final token = DeviceToken('t' * 43);
    Future<void> socket() => webSocketTransport(
      address,
      credential,
    ).connect(TransportHandlers(frame: (_) {}, closed: (_) {}), Abort());
    Future<void> door([DeviceToken? token]) =>
        httpDoor(address)
            .post(DoorPath.session, '{}', token: token, abort: Abort());
    await expectLater(socket(), throwsA(isA<HttpException>()));
    await credential.keep(token);
    await expectLater(socket(), throwsA(isA<HttpException>()));
    await expectLater(door(), throwsA(isA<HttpException>()));
    await expectLater(door(token), throwsA(isA<HttpException>()));
    expect(server.heard, isEmpty);
  });

  group('the transport', () {
    TransportHandlers handlers([void Function(String reason)? closed]) =>
        TransportHandlers(frame: (_) {}, closed: closed ?? (_) {});

    test('says who the client is on every connection, and shows its token in '
        'a header alone', () async {
      final keys = <String>[];
      final shown = <String?>[];
      final asked = <String>[];
      final server = await _serve((connection) {
        keys.add(connection.key);
        shown.add(connection.headers['authorization']);
        asked.addAll(
          connection.headers.entries
              .where((e) => e.key != 'authorization')
              .map((e) => e.value),
        );
        return (text: (_) {}, closed: null);
      });
      final token = DeviceToken('t' * 43);
      final store = MemoryCredentialStore();
      await store.settle(httpOf(server.address).origin, _key);
      final paired = await DeviceCredential.open(store, server.address);
      await paired.keep(token);
      for (final credential in [DeviceCredential.ofKey(_key), paired]) {
        final transport = webSocketTransport(server.address, credential);
        (await transport.connect(handlers(), Abort())).close();
      }
      await _until(() => expect(keys, [_key.value, _key.value]));
      expect(shown, [null, 'Bearer ${token.value}']);
      expect(asked.where((value) => value.contains(token.value)), isEmpty);
    });

    test('opens at an address that names no port, as that of a link', () async {
      final hosts = <String?>[];
      final server = await _serve((connection) {
        hosts.add(connection.headers['host']);
        return (text: (_) {}, closed: null);
      });
      final link = readPairingLink('http://localhost/pair#$fakeCode')!;
      final address = serviceAddress(['/service'], link.service)!;
      expect(address.hasPort, isFalse);
      // Nobody but root listens on port 80, so the test leads there to its own server.
      final dialled = <(Object?, int)>[];
      final connection = await IOOverrides.runZoned(
        () => _to(address).connect(handlers(), Abort()),
        socketStartConnect: (host, port, {sourceAddress, sourcePort = 0}) {
          dialled.add((host, port));
          return Zone.root.run(
            () => Socket.startConnect('127.0.0.1', server.address.port),
          );
        },
      );
      connection.close();
      expect(dialled, [('localhost', 80)]);
      expect(hosts, ['localhost']);
    });

    test(
      'asks for port 443 of a service over TLS that names no port',
      () async {
        final asked = _Asked();
        await HttpOverrides.runZoned(
          () => expectLater(
            _to(Uri.parse('wss://machine.example-tailnet.ts.net/service'))
                .connect(handlers(), Abort()),
            throwsA(isA<HttpException>()),
          ),
          createHttpClient: (_) => asked,
        );
        final [url] = asked.urls;
        expect((url.scheme, url.port), ('https', 443));
        expect(url.origin, 'https://machine.example-tailnet.ts.net');
      },
    );

    test('fails when nothing listens', () async {
      final server = await SocketServer.serve(
        (_) => (text: (_) {}, closed: null),
      );
      final address = server.address;
      await server.close();
      await expectLater(
        _to(address).connect(handlers(), Abort()),
        throwsA(anything),
      );
    });

    test('is not led to another place, which would get the token', () async {
      final other = await DoorServer.serve(200);
      addTearDown(other.close);
      final server = await DoorServer.serve(
        302,
        headers: {'location': '${httpOf(other.address)}'},
      );
      addTearDown(server.close);
      await expectLater(
        _to(server.address).connect(handlers(), Abort()),
        throwsA(anything),
      );
      expect(server.heard, hasLength(1));
      expect(other.heard, isEmpty);
    });

    test('does not tell of an end the client asked for, and sends nothing '
        'after it', () async {
      final heard = <String>[];
      var isGone = false;
      final server = await _serve(
        (_) => (text: heard.add, closed: () => isGone = true),
      );
      final closed = <String>[];
      final connection = await _to(server.address)
          .connect(handlers(closed.add), Abort());
      connection
        ..send('a')
        ..close()
        ..send('b');
      await _until(() => expect(isGone, isTrue));
      await Future<void>.delayed(const Duration(milliseconds: 20));
      expect(heard, ['a']);
      expect(closed, isEmpty);
    });

    test('tells once of an end, with the reason the service gave', () async {
      final server = await _serve((connection) {
        connection.close(_policy, 'goingAway');
        return (text: (_) {}, closed: null);
      });
      final closed = <String>[];
      await _to(server.address).connect(handlers(closed.add), Abort());
      await _until(() => expect(closed, ['goingAway']));
    });
  });
}

/// Commands of the sequences this client cannot make: it checks them itself before sending. It
/// removes no device that already left, and no bot that did. It asks for nothing of an update that the
/// state already says no to: a look within a minute, an offer that is gone, a notice of its own.
const _neverMade = {
  'answer-1 approve_with_token',
  'answer-3 approve_with_token',
  'unknown-1 lost_piece',
  'remove-2 device_chain',
  'remove-1 bot_removed_while_read',
  'look-2 update_changes_while_away',
  'look-1 update_at_the_computer',
  'start-1 update_at_the_computer',
  'leave-2 update_fails_and_nothing_changed',
  'leave-3 update_fails_and_nothing_changed',
  'leave-4 update_fails_and_nothing_changed',
  'start-1 update_goes_back',
  'leave-1 update_offer_gone',
  'look-1 update_two_devices',
  'dismiss-2 update_two_devices',
  'dismiss-3 update_two_devices',
};

Future<void> _replays(String file, Json sequence) async {
  final name = file.replaceAll('.json', '');
  final steps = stepsOf(sequence);
  final expected = sequence['expected']! as Json;
  final connections = <ServerConnection>[];
  final arrived = <CommandEnvelope>[];
  CommandEnvelope commandOf(Json step) =>
      CommandEnvelope.fromText(jsonEncode(step['envelope']));

  // A sequence about something else leaves out the reads this client also makes. They get no answer.
  final planned = {
    for (final step in steps)
      if (step['step'] == 'send') commandOf(step).command.runtimeType,
  };
  final server = await _serve((connection) {
    connections.add(connection);
    return (
      text: (text) {
        final envelope = CommandEnvelope.fromText(text);
        if (planned.contains(envelope.command.runtimeType)) {
          arrived.add(envelope);
        }
      },
      closed: null,
    );
  });
  // Time passes only where the sequence says so, and for the client to connect again.
  final clock = Clock();
  final (client, counted) = _start(server.address, setTimer: clock.setTimer);
  var pings = 0;
  var givenUp = 0;

  /// The client's own id for each id of the sequence. Null for a command it cannot make.
  final ids = <String, CommandId?>{};
  var connected = 0;
  var taken = 0;
  var told = 0;
  final notes = Notes();

  for (final step in steps) {
    switch (step['step']) {
      case 'holds':
        final (held, says) = heldBy(step, client.state);
        expect(held, says);
      case 'silence':
        final before = client.state.status;
        await clock.advance(step['ms']! as int);
        if (before == ConnectionStatus.live &&
            client.state.status == ConnectionStatus.offline) {
          givenUp++;
        }
      case 'connect':
        if (connected > 0) {
          await _until(
            () => expect(client.state.status, ConnectionStatus.offline),
          );
          // Each connection that broke soon doubles the wait before the next.
          await clock.advance(reconnectFirstMs * (1 << (connected - 1)));
        }
        connected++;
        await _until(() => expect(connections, hasLength(connected)));
      case 'disconnect':
        connections.last.drop();
      case 'send':
        final CommandEnvelope(:commandId, :command) = commandOf(step);
        final short = commandId.value.split('-').take(2).join('-');
        if (_neverMade.contains('$short $name')) {
          ids[commandId.value] = null;
          continue;
        }
        final resent = ids[commandId.value];
        if (resent == null) {
          _act(client, command);
        } else {
          await clock.advance(busyFirstMs); // the wait after a busy answer
        }
        await _until(() => expect(arrived.length, greaterThan(taken)));
        final made = arrived[taken++];
        final asked = command.toJson();
        if (command is MakeBot) {
          // The client names the folder of a new bot itself, after what it does.
          asked['folder'] = {
            'kind': 'fresh',
            'name': freshFolderName(command.job),
          };
        }
        expect(made.command.toJson(), asked);
        if (command is CommandPing) pings++;
        if (resent != null) expect(made.commandId, resent);
        ids[commandId.value] = made.commandId;
      default:
        final frame = {...step['envelope']! as Json};
        final id = frame['commandId'];
        if (ids.containsKey(id) && ids[id] == null) continue;
        if (ids[id] case final own?) {
          final reply = frame['reply']! as Json;
          frame['commandId'] = own.value;
          // The recorded client asks for older pages of a history whose page said there are none.
          // This one believes the page, so here the page says there are.
          if (reply['type'] == 'messagesRead') {
            frame['reply'] = {...reply, 'hasOlder': true};
          }
        }
        connections.last.send(jsonEncode(frame));
        told++;
        await _until(() => expect(counted.frames, told));
    }
    notes.take(client.state);
  }
  // What the server saw is checked above; what the client ignored shows in its state.
  expect({
    ...recorded(client.state),
    'liveness': {'pings': pings, 'givenUp': givenUp},
    'commands': expected['commands'],
    'ignored': expected['ignored'],
    'links': notes.links,
    'made': {
      for (final MapEntry(key: id, value: own) in ids.entries)
        if (own != null && notes.made.containsKey(own.value))
          id: notes.made[own.value],
    },
  }, expected);
}

/// What the owner or the screen does for the client to make [command]. Hello, the state and what is
/// already shown need nothing.
void _act(FoldClient client, Command command) {
  switch (command) {
    case ReadMessages(:final channelId, :final before):
      if (before == null) {
        client.show(channelId);
      } else {
        client.readOlder(channelId);
      }
    case ReadRequest(:final requestId):
      client.showRequest(requestId);
    case AnswerBotRequest(:final requestId, reply: OnceApproval()):
      client.answer(requestId, PlainChoice.approveOnce);
    case MarkRead(:final channelId, :final upTo):
      client.markRead(channelId, upTo);
    case DismissAway():
      client.dismissAway();
    case RemoveDevice(:final clientId):
      client.removeDevice(clientId);
    case NoticeDevice(:final clientId):
      client.noticeDevice(clientId);
    case CommandMakeDeviceLink():
      client.askForLink();
    case EndDeviceLink():
      client.endLink();
    case PostMessage(:final channelId, :final text):
      client.postMessage(channelId, text);
    case final MakeBot made:
      _makeBot(client, made);
    case NoticeBots(:final notices):
      // One that this client no longer shows too: a screen may be a frame behind.
      client.noticeBots([
        for (final SeenNotice(:botId, :noticeId) in notices)
          HeldNotice(
            bot: BotFace(
              botId: botId,
              name: 'Any',
              job: null,
              look: aBot(botId.value).look,
            ),
            removed: false,
            notice: _noticeOf(noticeId),
            behind: null,
          ),
      ]);
    case ReadFolderNotices(:final botId):
      client.showNotices(botId);
    case RemoveBot(:final botId):
      client.removeBot(botId);
    case ReadRemovedBots():
      client.readOlderRemoved();
    case final EditBot edited:
      _editBot(client, edited);
    case CommandLookForUpdate():
      client.lookForUpdate();
    case StartUpdate(:final offerId):
      client.startUpdate(offerId);
    case LeaveUpdate(:final runId):
      client.leaveUpdate(runId);
    case DismissUpdateNotice(:final noticeId):
      client.dismissUpdateNotice(noticeId);
    default:
  }
}

void _misbehaves() {
  bool isPiece(String text) => text.contains('"messageAppended"');
  final pieces = [for (var i = 0; i < 12; i++) 'pedaço $i '];

  /// The stand-in service behind a server. [say] sends each of its frames, counted per connection,
  /// and may send it otherwise. [hear] may keep a frame of the client from the service.
  Future<_Behind> setUpServer({
    void Function(
      ServerConnection connection,
      String text,
      int n,
      int connected,
    )?
    say,
    bool Function(ServerConnection connection, String text)? hear,
  }) async {
    final service = FakeService(awaySpace());
    final connections = <ServerConnection>[];
    final heard = <String>[];
    final server = await _serve((connection) {
      connections.add(connection);
      final connected = connections.length;
      var n = 0;
      final inner = service.connect(
        TransportHandlers(
          frame: (text) {
            n++;
            if (say == null) {
              connection.send(text);
            } else {
              say(connection, text, n, connected);
            }
          },
          closed: (reason) => connection.close(_policy, reason),
        ),
        Abort(),
      );
      return (
        text: (text) {
          heard.add(text);
          if (hear?.call(connection, text) ?? true) {
            unawaited(inner.then((c) => c.send(text)));
          }
        },
        closed: () => unawaited(inner.then((c) => c.close())),
      );
    });
    final (client, _) = _start(server.address);
    client.show(bentoTalk);
    return _Behind(service, client, connections, heard);
  }

  test('control: a good one carries a conversation and an approval', () async {
    final s = await setUpServer();
    await s.converged();
    s.write(pieces);
    final id = s.client.postMessage(bentoTalk, 'Olá, 👩\u200D💻').single;
    s.client.showRequest(pending);
    await _until(
      () => expect(s.client.answer(pending, PlainChoice.approveOnce), isTrue),
    );
    await _until(() => expect(s.client.state.requests, isEmpty));
    await s.converged();
    expect(s.service.applied(id), isTrue);
    expect(s.service.texts(bentoTalk).reversed.take(2), [
      'Olá, 👩\u200D💻',
      pieces.join(),
    ]);
    expect(s.connections, hasLength(1));
  });

  // Not between the fragments of one: dart:io then forgets the ones before the ping. The service
  // writes each message as one frame.
  test('cuts a message into fragments and pings between messages: nothing '
      'changes', () async {
    final s = await setUpServer(
      say: (connection, text, _, _) => connection
        ..ping()
        ..sendInPieces(text, 99),
    );
    await s.converged();
    s.write(pieces);
    await s.converged();
    expect(s.connections, hasLength(1));
  });

  test('repeats every frame: nothing shows twice', () async {
    final s = await setUpServer(
      say: (connection, text, _, _) => connection
        ..send(text)
        ..send(text),
    );
    await s.converged();
    s.write(pieces);
    s.client.postMessage(bentoTalk, 'uma vez');
    await s.converged();
    await _until(
      () => expect(
        s.service.texts(bentoTalk).where((t) => t == 'uma vez'),
        hasLength(1),
      ),
    );
    await s.converged();
    expect(s.connections, hasLength(1));
  });

  test('loses events: the client reads again what they were about', () async {
    var lost = 0;
    final s = await setUpServer(
      say: (connection, text, _, _) {
        if (isPiece(text) && ++lost % 4 == 0) return;
        connection.send(text);
      },
    );
    await s.converged();
    final before = s.heard.length;
    s.write(pieces);
    await s.converged();
    expect(lost, pieces.length);
    expect(
      s.heard.skip(before).where((t) => t.contains('"readMessages"')),
      isNotEmpty,
    );
    expect(s.connections, hasLength(1));
  });

  test('swaps neighbours: the text still comes out whole', () async {
    String? kept;
    final s = await setUpServer(
      say: (connection, text, _, _) {
        if (kept case final before?) {
          connection
            ..send(text)
            ..send(before);
          kept = null;
        } else if (isPiece(text)) {
          kept = text;
        } else {
          connection.send(text);
        }
      },
    );
    await s.converged();
    s.write(pieces);
    await s.converged();
  });

  final garbage = <String, void Function(ServerConnection)>{
    'text that is not JSON': (c) => c.send('<html>502</html>'),
    'JSON that is not a frame': (c) => c.send('{"seq":"1e9","event":null}'),
    "a frame past the contract's size": (c) =>
        c.send('{"pad":"${'a' * frameMaxBytes}"}'),
    'a binary message': (c) => c.sendBinary([1, 2, 3]),
    'text that is not UTF-8': (c) => c.sendRaw([0x81, 2, 0xc3, 0x28]),
    'bytes that are not a WebSocket frame': (c) =>
        c.sendRaw([0xff, 0xff, 0xff, 0xff]),
    'half a frame, then nothing: the connection is cut': (c) => c
      ..sendRaw([0x81, 100, 0x7b])
      ..drop(),
  };
  for (final MapEntry(key: what, value: spoil) in garbage.entries) {
    test('sends $what: the client starts over and misses nothing', () async {
      final s = await setUpServer();
      await s.converged();
      spoil(s.connections.first);
      s.service.post(
        bentoTalk,
        const BotAuthor(botId: bento),
        'Depois do lixo',
      );
      await _until(() => expect(s.connections, hasLength(2)));
      await s.converged();
      expect(s.service.texts(bentoTalk).last, 'Depois do lixo');
    });
  }

  test('cuts the connection every few frames: each message arrives once, in '
      'order', () async {
    // Longer each time, as a bad network that gets better.
    final s = await setUpServer(
      say: (connection, text, n, connected) =>
          n > 1 + connected ? connection.drop() : connection.send(text),
    );
    const sent = ['um', 'dois', 'três'];
    for (final text in sent) {
      s.client.postMessage(bentoTalk, text);
    }
    await _until(
      () => expect(s.service.texts(bentoTalk).reversed.take(3), sent.reversed),
    );
    await _until(() => expect(s.client.state.outgoing, isEmpty));
    await s.converged();
    expect(s.connections.length, greaterThan(2));
  });

  test('cannot decode a message: it says why it closes, and those bytes never '
      'go again', () async {
    final s = await setUpServer(
      hear: (connection, text) {
        if (!text.contains('ilegível')) return true;
        connection.close(1007, CloseReasonKnown.undecodableFrame.wire);
        return false;
      },
    );
    await s.converged();
    s.client
      ..postMessage(bentoTalk, 'ilegível')
      ..postMessage(bentoTalk, 'a próxima');
    await _until(() => expect(s.connections, hasLength(2)));
    await _until(() => expect(s.service.texts(bentoTalk).last, 'a próxima'));
    expect(s.heard.where((t) => t.contains('ilegível')), hasLength(1));
    await _until(() {
      final left = s.client.state.outgoing.single;
      expect(left.text, 'ilegível');
      expect(left.status, const Failed(Unheard.undecodable));
    });
  });
}

/// The stand-in service behind a socket, and the client of it.
final class _Behind {
  _Behind(this.service, this.client, this.connections, this.heard);
  final FakeService service;
  final FoldClient client;
  final List<ServerConnection> connections;
  final List<String> heard;

  Future<void> converged() => _until(() {
    final state = client.state;
    expect(state.status, ConnectionStatus.live);
    expect(state.owed.state, isFalse);
    expect(state.owed.pages, isEmpty);
    expect(
      shownHistory(state, bentoTalk)?.messages.map((m) => m.text),
      service.texts(bentoTalk),
    );
  });

  /// Writes a message in pieces, with nothing between them but the wire.
  void write(List<String> pieces) {
    const id = MessageId('m-in-pieces');
    service.emit(
      MessageCreated(
        message: aMessage(
          id.value,
          channel: bentoTalk.value,
          bot: bento.value,
          text: '',
          state: MessageStateKnown.writing,
        ),
      ),
    );
    var offset = 0;
    for (final text in pieces) {
      service.emit(
        MessageAppended(
          messageId: id,
          channelId: bentoTalk,
          offset: offset,
          text: text,
        ),
      );
      offset += text.length;
    }
    service.emit(
      MessageFinished(messageId: id, channelId: bentoTalk, length: offset),
    );
  }
}

FolderNotice _noticeOf(FolderNoticeId id) => FolderNotice(
  noticeId: id,
  clientId: const ClientId('client-any'),
  deviceName: 'Any',
  folderName: const FolderName('any'),
  at: const Timestamp('2026-12-21T07:45:00Z'),
  waiting: 0,
);

void _makeBot(FoldClient client, MakeBot made) {
  client
    ..openDraft()
    ..changeDraft(
      (draft, _) => draft.copyWith(
        name: made.name,
        job: made.job,
        look: made.look,
        work: (
          acts: made.acts,
          publishes: made.publishes,
          strength: made.strength,
        ),
      ),
    )
    ..makeBot();
}

void _editBot(FoldClient client, EditBot edited) {
  final folder = switch (edited.folder) {
    MakeFolder(:final path) => PlacePick(path, isNew: true),
    UseFolder(:final path) => PlacePick(path, isNew: false),
    _ => null,
  };
  client
    ..openEdit(edited.botId)
    ..changeEdit(
      (_, _) => BotChanges(
        look: edited.look,
        name: edited.name,
        job: edited.job,
        folder: folder,
        strength: edited.strength,
        acts: edited.acts,
        publishes: edited.publishes,
      ),
    )
    ..saveEdit();
}
