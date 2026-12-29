// How a device gets in: the client against the stand-in door and the stand-in service, whose bodies
// and frames cross the contract's codec. The port of apps/web/src/core/entry.test.ts. Each group
// that turns on who keeps the credential runs for the app of a phone and for a browser.
import 'dart:async';
import 'dart:convert';

import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/src/bots.dart'
    show decodeKept, encodeKept, newDraft;
import 'package:foldbots_client/src/entry.dart';
import 'package:test/test.dart';

import 'support/clock.dart';
import 'support/door.dart';
import 'support/scenario.dart';
import 'support/service.dart';
import 'support/setup.dart' show Memory, mostly;
import 'support/socket_server.dart';

const _suggested = 'Este aparelho';
const _name = 'Celular da Ana';
const _session = DoorPath.session;
const _pair = DoorPath.pair;
const _naming = ['naming', 'pairing', 'paired'];
const _gone = [
  EntryRefusalKnown.notPaired,
  EntryRefusalKnown.deviceRemoved,
  EntryRefusalKnown.deviceExpired,
];

/// Counts the sockets.
final class _Sockets implements Transport {
  _Sockets(this._transport);
  final Transport _transport;
  int count = 0;
  @override
  Future<Connection> connect(TransportHandlers handlers, Abort abort) {
    count++;
    return _transport.connect(handlers, abort);
  }
}

/// A door that a test answers itself.
final class _DoorOf implements Door {
  _DoorOf(this._post);
  final Future<DoorAnswer> Function(
    DoorPath path,
    String body,
    DeviceToken? token,
    Abort abort,
  )
  _post;
  @override
  Future<DoorAnswer> post(
    DoorPath path,
    String body, {
    DeviceToken? token,
    required Abort abort,
  }) => _post(path, body, token, abort);

  @override
  Future<FileAnswer> file(
    String body, {
    DeviceToken? token,
    required Abort abort,
  }) => throw StateError('no file is asked for here');
}

/// A store that keeps a key and cannot keep a token.
final class _ForgetsToken implements CredentialStore {
  @override
  Future<ClientKey> settle(String service, ClientKey offered) async => offered;
  @override
  Future<DeviceToken?> readToken(String service) async => null;
  @override
  Future<void> writeToken(String service, DeviceToken token) async =>
      throw StateError('no room');
}

String _stepOf(Entry? entry) => switch (entry) {
  null => '',
  EntryNaming() => 'naming',
  EntryPairing() => 'pairing',
  EntryPaired() => 'paired',
  EntryAlreadyIn() => 'alreadyIn',
  EntryBarred(:final why) => 'barred $why',
};

/// One run of the app, on a device that other runs may share.
final class _Run {
  _Run(this.device, this.service, this.clock, this.client, this._sockets);
  final FakeDevice device;
  final FakeService service;
  final Clock clock;
  final FoldClient client;
  final _Sockets _sockets;
  final steps = <String>[];

  ClientState get state => client.state;
  int get sockets => _sockets.count;
  ConnectionStatus get status => state.status;

  void lose() => service
    ..refuseConnections(refuse: true)
    ..dropConnections();
}

Future<_Run> _open({
  FakeDoor? door,
  FakeDevice? device,
  Door? through,
  CredentialStore? store,
  Link? link,
  FakeService? service,
  String? says = _name,
  Future<T> Function<T>(Future<T> Function() run)? inTurn,
  Memory? newBot,
  Memory? newChannel,
}) async {
  final on = device ?? FakeDevice(door ?? FakeDoor());
  final to = service ?? FakeService(awaySpace());
  final clock = Clock();
  final sockets = _Sockets(to);
  final client = FoldClient(
    sockets,
    setTimer: clock.setTimer,
    now: clock.now,
    random: mostly,
    newBot: newBot?.text,
    newChannel: newChannel?.text,
    entry: EntryOptions(
      door: through ?? on,
      credential: await DeviceCredential.open(
        store ?? on.store,
        FakeDevice.address,
      ),
      name: _suggested,
      link: link,
      inTurn: inTurn,
    ),
  );
  addTearDown(client.stop);
  final run = _Run(on, to, clock, client, sockets);
  client.listen(() {
    final step = _stepOf(client.state.entry);
    if (step != (run.steps.lastOrNull ?? '')) run.steps.add(step);
    if (step == 'naming' && says != null) {
      scheduleMicrotask(() => client.enter(says));
    }
  });
  client.start();
  await clock.settle();
  return run;
}

/// All that the client holds is this refusal.
void _expectBarred(
  _Run run,
  Barred why, {
  bool lostText = false,
  bool? others,
}) {
  final state = run.state;
  final entry = state.entry;
  expect(entry, isA<EntryBarred>());
  entry as EntryBarred;
  expect([entry.why, entry.lostText, entry.others], [why, lostText, others]);
  expect(state.status, ConnectionStatus.offline);
  expect([state.space, state.clientId, state.devices], [null, null, null]);
  expect(state.channels, isEmpty);
  expect(state.histories, isEmpty);
  expect(state.outgoing, isEmpty);
  expect(state.pending, isEmpty);
}

BarredByService _by(EntryRefusal why) => BarredByService(why);
DoorAnswer _refused(int status, EntryRefusalKnown why) =>
    (status: status, body: refusedBody(why.wire));

/// What an app keeps of a bot and of a channel that were asked for and had no answer yet.
({Memory newBot, Memory newChannel}) _askedBefore() {
  String text(String id, Command command) => jsonEncode(
    CommandEnvelope(
      commandId: CommandId(id.padRight(22, '0')),
      command: command,
    ).toJson(),
  );
  const bot = MakeBot(
    spaceId: theSpace,
    name: 'Drake',
    job: 'Reads the contracts',
    look: firstLook,
    folder: UseFolder(path: FolderPath('contracts')),
    strength: StrengthKnown.strongest,
    acts: ActsKnown.directly,
    publishes: PublishesKnown.asksToSend,
  );
  const channel = MakeChannel(
    spaceId: theSpace,
    name: 'Launch',
    botIds: [bento, coral],
  );
  return (
    newBot: Memory()
      ..kept = encodeKept((
        draft: null,
        asked: (text: text('command-bot', bot), clientId: null),
      )),
    newChannel: Memory()..kept = text('command-channel', channel),
  );
}

void main() {
  // Two computers can be behind one address, one after the other, as at the end of a tunnel: what is
  // kept under that address is then of the first.
  group('what was asked for of a service that this device is no longer in', () {
    for (final isBrowser in [false, true]) {
      test('is not sent to the one that a link lets it into, in '
          '${isBrowser ? 'a browser' : 'an app'}', () async {
        final (:newBot, :newChannel) = _askedBefore();
        final door = FakeDoor();
        final run = await _open(
          device: FakeDevice(door, isBrowser: isBrowser),
          link: door.link(),
          newBot: newBot,
          newChannel: newChannel,
        );
        await run.clock.advance(entrySaidMs);
        expect(run.status, ConnectionStatus.live);
        final sent = run.service.commands.map((c) => c.command);
        expect(sent.whereType<MakeBot>(), isEmpty);
        expect(sent.whereType<MakeChannel>(), isEmpty);
        expect((newBot.kept, newChannel.kept), (null, null));
        expect(run.state.making, isNull);
        expect(run.state.channelActs, isEmpty);
        expect(run.state.pending, isEmpty);
      });
    }

    test('nor what another copy of the app asked for since this one '
        'started', () async {
      final (:newBot, :newChannel) = _askedBefore();
      final (mine, myChannel) = (Memory(), Memory());
      final door = FakeDoor();
      final run = await _open(
        link: door.link(),
        door: door,
        says: null,
        newBot: mine,
        newChannel: myChannel,
      );
      final draft = newDraft(
        MakePage.quick,
        mostly,
        null,
      ).copyWith(name: 'Lia', touched: true);
      final (draft: _, :asked) = decodeKept(newBot.kept);
      mine.kept = encodeKept((draft: draft, asked: asked));
      myChannel.kept = newChannel.kept;
      run.client.enter(_name);
      await run.clock.advance(entrySaidMs);
      expect(run.status, ConnectionStatus.live);
      // What is only filled in goes when the owner presses, and stays.
      expect(mine.kept, encodeKept((draft: draft, asked: null)));
      expect(myChannel.kept, isNull);
    });

    test('is not kept by a device that was removed, whichever copy '
        'asked', () async {
      final (:newBot, :newChannel) = _askedBefore();
      final (mine, myChannel) = (Memory(), Memory());
      final run = await _open(
        device: FakeDevice(FakeDoor(), isIn: true),
        newBot: mine,
        newChannel: myChannel,
      );
      mine.kept = newBot.kept;
      myChannel.kept = newChannel.kept;
      run.service.dropConnections(deviceRemoved.wire);
      await run.clock.settle();
      _expectBarred(run, _by(deviceRemoved), others: false);
      expect((mine.kept, myChannel.kept), (null, null));
    });

    test('stays when another instance of the app paired again, and this one '
        'held the token of before', () async {
      final door = FakeDoor();
      final device = FakeDevice(door, isIn: true);
      final (newBot, newChannel) = (Memory(), Memory());
      final stale = await _open(
        device: device,
        newBot: newBot,
        newChannel: newChannel,
      );
      stale.lose();
      await stale.clock.advance(reconnectFirstMs); // a try that never opened
      door.leave(deviceExpired);
      final again = await _open(device: device, link: door.link());
      expect(again.status, ConnectionStatus.live);
      final asked = _askedBefore();
      newBot.kept = asked.newBot.kept;
      newChannel.kept = asked.newChannel.kept;

      stale.service.refuseConnections(refuse: false);
      await stale.clock.advance(reconnectMaxMs);
      expect(stale.status, ConnectionStatus.live);
      expect(stale.state.entry, isNull);
      expect(newBot.kept, asked.newBot.kept);
      expect(newChannel.kept, asked.newChannel.kept);
    });

    test(
      'goes on to the one that this device is still in, link or not',
      () async {
        for (final hasLink in [false, true]) {
          final (:newBot, :newChannel) = _askedBefore();
          final door = FakeDoor();
          final run = await _open(
            device: FakeDevice(door, isIn: true),
            link: hasLink ? door.link() : null,
            newBot: newBot,
            newChannel: newChannel,
          );
          expect(run.service.received<MakeBot>(), hasLength(1));
          expect(run.service.received<MakeChannel>(), hasLength(1));
        }
      },
    );
  });

  group('what an answer says of this device', () {
    Matcher refusedFor(EntryRefusal why) =>
        isA<VerdictRefused>().having((v) => v.why, 'why', why);

    test('only a 401 of /session that gives a reason says that it is not '
        'authorised', () {
      for (final why in _gone) {
        expect(judgeSession(_refused(401, why)), refusedFor(why));
      }
      final later = judgeSession((
        status: 401,
        body: refusedBody('aReasonOfLater'),
      ));
      expect((later as VerdictRefused).why.toJson(), 'aReasonOfLater');
      // Something else on the way may answer 401 too.
      for (final body in ['', '<html>', '{}']) {
        expect(judgeSession((status: 401, body: body)), VerdictOpen.unknown);
      }
      // The same words under another status say nothing.
      for (final status in [200, 400, 403, 410, 413, 429, 500, 503]) {
        expect(
          judgeSession(_refused(status, deviceRemoved)),
          VerdictOpen.unknown,
          reason: '$status',
        );
      }
      expect(judgeSession(null), VerdictOpen.unknown);
    });

    test('a 204 is in, a 404 is a service older than the question, and a page '
        'of someone else is neither', () {
      expect(judgeSession((status: 204, body: '')), isA<VerdictIn>());
      expect(
        judgeSession((status: 404, body: 'there is nothing here')),
        VerdictOpen.older,
      );
      expect(
        judgeSession((status: 200, body: '<!doctype html>')),
        VerdictOpen.unknown,
      );
    });

    test("a link is refused only by a reason, and used only by the contract's "
        'answer', () {
      expect(
        judgePair((status: 200, body: '{"clientId":"client_1"}')),
        isA<VerdictIn>().having((v) => v.token, 'token', isNull),
      );
      for (final (status, why) in [
        (404, EntryRefusalKnown.linkUnknown),
        (410, EntryRefusalKnown.linkUsed),
        (410, EntryRefusalKnown.linkExpired),
        (409, EntryRefusalKnown.tooManyDevices),
        (429, EntryRefusalKnown.tooManyAttempts),
        (400, EntryRefusalKnown.invalid),
      ]) {
        expect(judgePair(_refused(status, why)), refusedFor(why));
      }
      expect(
        judgePair((status: 418, body: refusedBody('aReasonOfLater'))),
        isA<VerdictRefused>(),
      );
      for (final answer in [
        null,
        (status: 200, body: '<!doctype html>'),
        (status: 404, body: 'there is nothing here'),
        (status: 502, body: ''),
      ]) {
        expect(judgePair(answer), VerdictOpen.unknown);
      }
      // The contract reads these three from the status alone.
      for (final status in [403, 413, 503]) {
        expect(
          judgePair(_refused(status, EntryRefusalKnown.linkUsed)),
          VerdictOpen.unknown,
          reason: '$status',
        );
      }
    });
  });

  group("the link in a page's address", () {
    (Link?, String?) open(String address) {
      String? replaced;
      final link = takeLink(
        Uri.parse('https://bots.example$address'),
        (to) => replaced = to,
      );
      return (link, replaced);
    }

    test('leaves the address as it is read, whatever it is', () {
      for (final code in [fakeCode, 'short', '', '$fakeCode.', '%20%20']) {
        final (link, replaced) = open('/pair#$code');
        expect(link?.code, code);
        expect(replaced, '/');
        if (code.isNotEmpty) expect('$link', isNot(contains(code)));
      }
    });

    test("is not a conversation's address, nor anything on another page", () {
      for (final address in ['/#/c/channel-1', '/', '/other#x']) {
        expect(open(address), (null, null));
      }
      // On this path a link pasted over the conversation would change only what follows the `#`,
      // and no page would load to read it.
      expect(open('/pair?a=b#/c/channel-1'), (null, '/?a=b#/c/channel-1'));
    });
  });

  group('an app that starts', _starts);
  group('a connection that ends', _ends);
  group('an app opened by a link', _linked);
  group(
    'in a browser, whose token is a cookie, an app opened by a link',
    _inBrowser,
  );
  group('the code and the token', _secrets);
  group('the door of a real service', _realDoor);
}

void _starts() {
  test('asks with its key and its token, and opens the socket when the device '
      'is in', () async {
    final device = FakeDevice(FakeDoor(), isIn: true);
    final run = await _open(device: device);
    final Knock(:path, :body, :token) = device.asked.single;
    expect([path, SessionRequest.fromText(body).key], [_session, device.key]);
    expect(token, isNotNull);
    expect([run.status, run.state.entry], [ConnectionStatus.live, null]);
    expect([run.sockets, run.steps], [1, isEmpty]);
  });

  for (final why in _gone) {
    test('that hears ${why.wire} says so, opens no socket and asks no '
        'more', () async {
      final door = FakeDoor();
      final isPaired = why != EntryRefusalKnown.notPaired;
      final device = FakeDevice(door, isIn: isPaired);
      if (isPaired) door.leave(why);
      final run = await _open(device: device);
      _expectBarred(run, _by(why));
      await run.clock.advance(10 * reconnectMaxMs);
      expect(run.sockets, 0);
      expect(device.paths, [_session]);
      expect(run.clock.pending, 0);
    });
  }

  test('is served as before by a service with no /session', () async {
    final run = await _open(
      door: FakeDoor()..answersOnly((status: 404, body: '')),
    );
    expect([run.status, run.sockets], [ConnectionStatus.live, 1]);
    expect(run.steps, isEmpty);
  });

  for (final status in [400, 403, 405, 413, 500, 503, 200, null]) {
    test('leaves it to the socket when the answer is $status, and never '
        'speaks of a link', () async {
      final door = FakeDoor()
        ..answersOnly(status == null ? null : (status: status, body: ''));
      final service = FakeService(awaySpace())..refuseConnections(refuse: true);
      final run = await _open(door: door, service: service);
      await run.clock.advance(reconnectFirstMs ~/ 2);
      expect([run.status, run.state.entry], [ConnectionStatus.offline, null]);
      service.refuseConnections(refuse: false);
      await run.clock.advance(reconnectMaxMs);
      expect(run.status, ConnectionStatus.live);
      expect(run.steps, isEmpty);
    });
  }

  test('that hears nothing asks again at once when the owner says so, and not '
      'more than once', () async {
    final door = FakeDoor()..answersOnly(null);
    final device = FakeDevice(door, isIn: true);
    final service = FakeService(awaySpace())..refuseConnections(refuse: true);
    final run = await _open(device: device, service: service);
    expect([run.status, device.paths.length], [ConnectionStatus.offline, 1]);
    run.client
      ..tryAgain()
      ..tryAgain();
    await run.clock.settle();
    expect(device.paths, hasLength(2));
    door.answersAgain();
    service.refuseConnections(refuse: false);
    run.client.tryAgain();
    await run.clock.settle();
    expect([run.status, run.sockets], [ConnectionStatus.live, 3]);
    run.client.tryAgain();
    expect(run.status, ConnectionStatus.live);
  });

  test('does not wait for ever for an answer', () async {
    final door = FakeDoor();
    final answer = door.holdNext(_session);
    final run = await _open(device: FakeDevice(door, isIn: true));
    expect([run.status, run.sockets], [ConnectionStatus.connecting, 0]);
    await run.clock.advance(connectTimeoutMs);
    expect([run.status, run.sockets], [ConnectionStatus.live, 1]);
    answer();
  });

  test('that is stopped while it asks opens nothing', () async {
    final door = FakeDoor();
    final answer = door.holdNext(_session);
    final run = await _open(device: FakeDevice(door, isIn: true));
    run.client.stop();
    answer();
    await run.clock.advance(reconnectMaxMs);
    expect([run.sockets, run.clock.pending], [0, 0]);
  });
}

void _ends() {
  Future<_Run> paired({FakeDoor? door, FakeService? service}) => _open(
    device: FakeDevice(door ?? FakeDoor(), isIn: true),
    service: service,
  );
  void removed(_Run run) => run.service.dropConnections(deviceRemoved.wire);

  test('is asked about when it failed before it opened, and not when it had '
      'opened', () async {
    final run = await paired();
    run.service.dropConnections();
    await run.clock.advance(reconnectFirstMs);
    expect(run.status, ConnectionStatus.live);
    expect(run.device.paths, [_session]);
    run.lose();
    await run.clock.advance(2 * reconnectFirstMs);
    expect(run.status, ConnectionStatus.offline);
    expect(run.device.paths, [_session]);
    run.service.refuseConnections(refuse: false);
    await run.clock.advance(4 * reconnectFirstMs);
    expect(run.status, ConnectionStatus.live);
    expect(run.device.paths, [_session, _session]);
  });

  for (final why in _gone) {
    test('and is not let in again (${why.wire}) drops all it held', () async {
      final door = FakeDoor();
      final run = await paired(door: door);
      expect(run.state.space, isNotNull);
      run.lose();
      if (why == EntryRefusalKnown.notPaired) {
        door.answersOnly(_refused(401, why));
      } else {
        door.leave(why);
      }
      await run.clock.advance(4 * reconnectFirstMs);
      _expectBarred(run, _by(why));
      run.service.refuseConnections(refuse: false);
      final opened = run.sockets;
      await run.clock.advance(10 * reconnectMaxMs);
      expect([run.sockets, run.clock.pending], [opened, 0]);
    });
  }

  test('with deviceRemoved drops all it held and what was on its way, and '
      'stops', () async {
    final run = await paired();
    final release = run.client.show(bentoTalk);
    await run.clock.settle();
    expect(run.state.histories, hasLength(1));
    run.service.goSilent(silent: true);
    run.client.postMessage(bentoTalk, 'não chegou a sair');
    run.service.goSilent(silent: false);
    removed(run);
    _expectBarred(run, _by(deviceRemoved), lostText: true, others: false);
    release();
    await run.clock.advance(10 * reconnectMaxMs);
    _expectBarred(run, _by(deviceRemoved), lostText: true, others: false);
    expect([run.sockets, run.clock.pending], [1, 0]);
    expect(run.device.paths, [_session]);
  });

  test('with deviceRemoved says that a text was lost only when there was '
      'one', () async {
    Future<bool> lost(FutureOr<void> Function(_Run run) happens) async {
      final run = await paired();
      await happens(run);
      removed(run);
      return (run.state.entry! as EntryBarred).lostText;
    }

    expect(await lost((_) {}), isFalse);
    // The service has this one.
    expect(
      await lost((run) async {
        run.client.postMessage(bentoTalk, 'chegou');
        await run.clock.settle();
      }),
      isFalse,
    );
    expect(await lost((run) => run.client.holdsUnsent(() => true)), isTrue);
    expect(await lost((run) => run.client.holdsUnsent(() => true)()), isFalse);
  });

  test('knows whether another device was in only while it had the list as it '
      'is now', () async {
    Future<bool?> others({
      required bool more,
      required bool byDoor,
      int version = 5,
    }) async {
      final door = FakeDoor();
      final run = await paired(
        door: door,
        service: FakeService(awaySpace(), version: version),
      );
      if (more) run.service.letIn('Outro');
      await run.clock.settle();
      door.leave(deviceRemoved);
      if (byDoor) {
        run.lose();
      } else {
        removed(run);
      }
      await run.clock.advance(4 * reconnectFirstMs);
      return (run.state.entry! as EntryBarred).others;
    }

    expect(await others(more: true, byDoor: false), isTrue);
    expect(await others(more: false, byDoor: false), isFalse);
    // It was away meanwhile.
    expect(await others(more: true, byDoor: true), isNull);
    expect(await others(more: false, byDoor: true), isNull);
    // The service has no list.
    expect(await others(more: false, byDoor: false, version: 3), isNull);

    final run = await paired();
    run.service
      ..goSilent(silent: true)
      ..dropConnections();
    await run.clock.advance(2 * reconnectFirstMs);
    expect(run.sockets, 2);
    removed(run);
    // The list is still the one of the connection before.
    _expectBarred(run, _by(deviceRemoved));
  });

  test("says that an answer on its way was lost when it was one of the owner's "
      'own, whichever way it ends', () async {
    Future<bool> lost(
      Choice choice, {
      required bool taken,
      required bool byDoor,
    }) async {
      final door = FakeDoor();
      final run = await paired(
        door: door,
        service: FakeService(requestsSpace()),
      );
      run.client.showRequest(labels);
      await run.clock.settle();
      run.service.goSilent(silent: !taken);
      expect(run.client.answer(labels, choice), isTrue);
      await run.clock.settle();
      run.service.goSilent(silent: false);
      door.leave(deviceRemoved);
      if (byDoor) {
        run.lose();
      } else {
        removed(run);
      }
      await run.clock.advance(4 * reconnectFirstMs);
      return (run.state.entry! as EntryBarred).lostText;
    }

    const words = OwnReplies([
      QuestionReply(chosen: [], ownWords: 'Três vezes'),
    ]);
    expect(await lost(words, taken: false, byDoor: false), isTrue);
    expect(await lost(words, taken: false, byDoor: true), isTrue);
    // The service has it, or it had no text.
    expect(await lost(words, taken: true, byDoor: false), isFalse);
    expect(
      await lost(PlainChoice.dismiss, taken: false, byDoor: false),
      isFalse,
    );
  });

  test('with deviceRemoved forgets what was shown, for whoever starts it '
      'again', () async {
    final run = await paired();
    run.client.show(bentoTalk);
    await run.clock.settle();
    removed(run);
    final before = run.service.commands.length;
    run.client.start();
    await run.clock.settle();
    expect(run.status, ConnectionStatus.live);
    expect(run.state.histories, isEmpty);
    expect(run.service.commands.skip(before).map((c) => c.command), [
      isA<Hello>(),
      isA<CommandReadState>(),
    ]);
  });

  test('with an answer of 401 from something else keeps what it held, and goes '
      'on', () async {
    final door = FakeDoor();
    final run = await paired(door: door);
    run.client.holdsUnsent(() => true);
    run.lose();
    door.answersOnly((status: 401, body: '<!doctype html>'));
    await run.clock.advance(4 * reconnectFirstMs);
    expect([run.state.entry, run.state.space?.name], [null, 'Lume']);
    run.service.refuseConnections(refuse: false);
    door.answersAgain();
    await run.clock.advance(reconnectMaxMs);
    expect([run.status, run.state.entry], [ConnectionStatus.live, null]);
  });

  test('with any other reason keeps what it held', () async {
    final run = await paired();
    run.service.dropConnections(CloseReasonKnown.goingAway.wire);
    expect([run.status, run.state.entry], [ConnectionStatus.offline, null]);
    expect(run.state.space?.name, 'Lume');
  });
}

void _linked() {
  test('is authorised once, says so by the name it gave, keeps its token, and '
      'then shows the space', () async {
    final door = FakeDoor();
    final run = await _open(door: door, link: door.link());
    expect(run.steps, _naming);
    final asked = PairRequest.fromText(run.device.pairs.single.body);
    expect(
      [asked.code.value, asked.name, asked.key],
      [fakeCode, _name, run.device.key],
    );
    expect(run.status, ConnectionStatus.live);
    expect((run.state.entry! as EntryPaired).name, _name);
    expect(
      await run.device.store.readToken(FakeDevice.address.origin),
      isNotNull,
    );
    await run.clock.advance(entrySaidMs);
    expect([run.status, run.state.entry], [ConnectionStatus.live, null]);
    expect(run.sockets, 1);
    // And the next run gets in with what this one kept.
    run.client.stop();
    final next = await _open(device: run.device);
    expect([next.status, next.steps], [ConnectionStatus.live, isEmpty]);
  });

  test('waits for the owner to name the device, and uses the link only '
      'then', () async {
    final door = FakeDoor();
    final run = await _open(door: door, link: door.link(), says: null);
    await run.clock.advance(10 * reconnectMaxMs);
    expect((run.state.entry! as EntryNaming).name, _suggested);
    expect(run.device.paths, [_session]);
    expect([run.sockets, run.clock.pending], [0, 0]);
    for (final none in ['  ', '', 'a' * 41]) {
      expect(run.client.enter(none), isFalse);
    }
    expect(run.state.entry, isA<EntryNaming>());
    expect(run.client.enter(' Tablet da cozinha '), isTrue);
    expect((run.state.entry! as EntryPairing).name, 'Tablet da cozinha');
    expect(run.client.enter('Outro'), isFalse);
    await run.clock.settle();
    expect(run.device.pairs.map((a) => PairRequest.fromText(a.body).name), [
      'Tablet da cozinha',
    ]);
    expect(run.status, ConnectionStatus.live);
    expect((run.state.entry! as EntryPaired).name, 'Tablet da cozinha');
  });

  test('on a device that is in already does not use it, and says so until the '
      'owner goes on', () async {
    final door = FakeDoor();
    final run = await _open(
      device: FakeDevice(door, isIn: true),
      link: door.link(),
    );
    await run.clock.advance(10 * entrySaidMs);
    expect(run.status, ConnectionStatus.live);
    expect(run.steps, ['alreadyIn']);
    expect(run.device.paths, [_session]);
    run.client.goOn();
    expect(run.state.entry, isNull);
    final other = await _open(
      device: FakeDevice(door, key: ClientKey('o' * 22)),
      link: Link(fakeCode),
    );
    expect(other.steps, _naming);
  });

  for (final (why, set) in <(EntryRefusalKnown, void Function(FakeDoor, bool))>[
    (EntryRefusalKnown.tooManyDevices, (door, on) => door.full = on),
    (EntryRefusalKnown.tooManyAttempts, (door, on) => door.guessed = on),
  ]) {
    test('that hears ${why.wire} keeps the link and the name, and the owner '
        'tries again with them', () async {
      final door = FakeDoor();
      if (why == EntryRefusalKnown.tooManyDevices) door.link();
      set(door, true);
      final run = await _open(door: door, link: Link(fakeCode));
      _expectBarred(run, _by(why));
      run.client.tryAgain();
      await run.clock.settle();
      _expectBarred(run, _by(why));
      set(door, false);
      door.link();
      run.client.tryAgain();
      expect((run.state.entry! as EntryPairing).name, _name);
      await run.clock.settle();
      expect(run.status, ConnectionStatus.live);
      expect((run.state.entry! as EntryPaired).name, _name);
    });
  }

  test('has no link to try again after any other answer', () async {
    final run = await _open(link: Link(fakeCode));
    run.client.tryAgain();
    await run.clock.settle();
    _expectBarred(run, _by(EntryRefusalKnown.linkUnknown));
    expect(run.device.paths, [_session, _session, _pair]);
  });

  for (final why in [deviceRemoved, deviceExpired]) {
    test('comes back after ${why.wire}', () async {
      final door = FakeDoor();
      final device = FakeDevice(door, isIn: true);
      door.leave(why);
      final run = await _open(device: device, link: door.link());
      expect([run.steps, run.status], [_naming, ConnectionStatus.live]);
    });
  }

  test('and removed while it says that it got in goes on saying that it was '
      'removed', () async {
    final door = FakeDoor();
    final run = await _open(door: door, link: door.link());
    expect(run.state.entry, isA<EntryPaired>());
    run.service.dropConnections(deviceRemoved.wire);
    await run.clock.advance(2 * entrySaidMs);
    _expectBarred(run, _by(deviceRemoved), others: false);
    expect(run.clock.pending, 0);
  });

  for (final (once, isIn, isOlder) in [
    ('the device is in already', true, false),
    ('it let the device in', false, false),
    ('the service is older than links', true, true),
  ]) {
    test('forgets it when $once', () async {
      final door = FakeDoor();
      final link = door.link();
      if (isOlder) door.answersOnly((status: 404, body: ''));
      final run = await _open(
        device: FakeDevice(door, isIn: isIn),
        link: link,
      );
      expect(run.status, ConnectionStatus.live);
      final asked = run.device.paths;
      // The one answer that a link still held would be used for.
      door.answersOnly(_refused(401, EntryRefusalKnown.notPaired));
      run.lose();
      await run.clock.advance(4 * reconnectFirstMs);
      _expectBarred(run, _by(EntryRefusalKnown.notPaired));
      expect(run.device.paths, [...asked, _session]);
    });
  }

  test('goes on out of turn when it is refused a turn', () async {
    final door = FakeDoor();
    final run = await _open(
      door: door,
      link: door.link(),
      inTurn: <T>(run) async => throw StateError('denied'),
    );
    expect([run.steps, run.status], [_naming, ConnectionStatus.live]);
  });

  test('is one device still when the same one uses another link', () async {
    final door = FakeDoor();
    final link = door.link();
    await _open(door: door, link: link);
    // Its token is gone, and its key is not.
    final again = await _open(door: door, link: door.link('N' * 22));
    expect([again.steps, door.devices], [_naming, 1]);
  });

  for (final (why, once, before)
      in <(EntryRefusalKnown, String, void Function(FakeDoor))>[
        (EntryRefusalKnown.linkUnknown, 'nobody made it', (_) {}),
        (
          EntryRefusalKnown.linkUnknown,
          'the service started again',
          (door) => door
            ..link()
            ..restart(),
        ),
        (
          EntryRefusalKnown.linkExpired,
          'its time is over',
          (door) => door
            ..link()
            ..endLinks(),
        ),
        (
          EntryRefusalKnown.linkExpired,
          'another took its place',
          (door) => door
            ..link()
            ..link('N' * 22),
        ),
      ]) {
    test('hears ${why.wire} when $once, opens no socket and tries no '
        'more', () async {
      final door = FakeDoor();
      before(door);
      final run = await _open(door: door, link: Link(fakeCode));
      await run.clock.advance(10 * reconnectMaxMs);
      _expectBarred(run, _by(why));
      expect([run.sockets, run.clock.pending], [0, 0]);
      expect(run.device.paths, [_session, _session, _pair]);
    });
  }

  test('another device used hears linkUsed', () async {
    final door = FakeDoor();
    await _open(door: door, link: door.link());
    final late = await _open(
      device: FakeDevice(door, key: ClientKey('o' * 22)),
      link: Link(fakeCode),
    );
    _expectBarred(late, _by(EntryRefusalKnown.linkUsed));
    expect([late.sockets, door.devices], [0, 1]);
  });

  for (final code in ['', 'C' * 21, 'C' * 23, '${'C' * 21}!', '${'C' * 21}%']) {
    test('with "$code" for a code sends it to no one', () async {
      final door = FakeDoor()..link();
      final run = await _open(door: door, link: Link(code));
      _expectBarred(run, BarredHere.linkCut);
      expect([run.sockets, run.device.pairs], [0, isEmpty]);
    });
  }

  test('is not used by an app whose key the device does not keep', () async {
    final door = FakeDoor();
    final device = FakeDevice(door);
    final run = await _open(
      device: device,
      store: _KeepsNothing(),
      link: door.link(),
    );
    await run.clock.advance(10 * reconnectMaxMs);
    _expectBarred(run, BarredHere.notKept);
    expect(device.paths, [_session]);
    expect([run.sockets, door.devices], [0, 0]);
    expect((await _open(door: door, link: Link(fakeCode))).steps, _naming);
  });

  test('goes on with a key the device does not keep when the service is older '
      'than links', () async {
    final run = await _open(
      door: FakeDoor()..answersOnly((status: 404, body: '')),
      store: _KeepsNothing(),
    );
    expect([run.status, run.state.entry], [ConnectionStatus.live, null]);
  });

  test('says so when the device does not keep the token, and does not go on as '
      'if it had', () async {
    final door = FakeDoor();
    final run = await _open(
      door: door,
      store: _ForgetsToken(),
      link: door.link(),
    );
    await run.clock.advance(10 * reconnectMaxMs);
    _expectBarred(run, BarredHere.notKept);
    expect([run.sockets, run.device.pairs.length], [0, 1]);
  });

  test('keeps the token of a link that was used, also when the app stopped '
      'meanwhile', () async {
    final door = FakeDoor();
    final answer = door.holdNext(_pair);
    // An app that is stopped gives its question up, and its answer may be here already.
    final device = FakeDevice(door);
    final run = await _open(
      device: device,
      through: _DoorOf(
        (path, body, token, _) =>
            device.post(path, body, token: token, abort: Abort()),
      ),
      link: door.link(),
    );
    run.client.stop();
    answer();
    await run.clock.settle();
    expect(await device.store.readToken(FakeDevice.address.origin), isNotNull);
    final next = await _open(device: device);
    expect([next.status, next.steps], [ConnectionStatus.live, isEmpty]);
  });

  test('whose answer is lost sends the same body again, and is one '
      'device', () async {
    final door = FakeDoor();
    final link = door.link();
    door.loseNext(_pair);
    final run = await _open(door: door, link: link);
    expect([run.status, run.state.entry], [ConnectionStatus.offline, null]);
    expect(
      [
        await run.device.store.readToken(FakeDevice.address.origin),
        run.sockets,
      ],
      [null, 0],
    );
    await run.clock.advance(reconnectFirstMs);
    final [first, second] = run.device.pairs;
    expect(second.body, first.body);
    expect(run.steps, ['naming', 'pairing', '', 'pairing', 'paired']);
    expect([run.status, door.devices], [ConnectionStatus.live, 1]);
  });

  test('whose answer is lost is let in by the same link though a newer one was '
      'made', () async {
    final door = FakeDoor();
    final link = door.link();
    door.loseNext(_pair);
    final run = await _open(door: door, link: link);
    door.link('N' * 22);
    await run.clock.advance(reconnectFirstMs);
    expect([run.status, door.devices], [ConnectionStatus.live, 1]);
  });

  test('whose answer is lost, and whose link then ends, hears '
      'linkUsed', () async {
    final door = FakeDoor();
    final link = door.link();
    door.loseNext(_pair);
    final run = await _open(door: door, link: link);
    door.endLinks();
    await run.clock.advance(reconnectFirstMs);
    _expectBarred(run, _by(EntryRefusalKnown.linkUsed));
  });

  test('keeps it for when the service can say who this is', () async {
    final door = FakeDoor()..answersOnly((status: 503, body: ''));
    final run = await _open(door: door, link: door.link());
    expect([run.status, run.state.entry], [ConnectionStatus.offline, null]);
    expect(
      [run.device.paths, run.sockets],
      [
        [_session],
        0,
      ],
    );
    door.answersAgain();
    await run.clock.advance(reconnectFirstMs);
    expect([run.steps, run.status], [_naming, ConnectionStatus.live]);
  });

  test('goes on without it when the service is older than links', () async {
    final run = await _open(
      door: FakeDoor()..answersOnly((status: 404, body: '')),
      link: Link(fakeCode),
    );
    expect([run.steps, run.status], [isEmpty, ConnectionStatus.live]);
    expect(run.device.paths, [_session]);
  });

  test('and does not hear whether it is in keeps the link, and asks '
      'again', () async {
    final door = FakeDoor();
    final link = door.link();
    final release = door.holdNext(_pair);
    final run = await _open(door: door, link: link);
    door.answersOnly(null);
    release();
    await run.clock.settle();
    expect([run.status, run.state.entry], [ConnectionStatus.offline, null]);
    door.answersAgain();
    await run.clock.advance(reconnectFirstMs);
    expect(run.steps, ['naming', 'pairing', '', 'paired']);
    expect([run.status, door.devices], [ConnectionStatus.live, 1]);
  });

  test(
    'and removed at once says so, and does not try the link again',
    () async {
      final door = FakeDoor();
      final link = door.link();
      final release = door.holdNext(_pair);
      final run = await _open(door: door, link: link);
      door.leave(deviceRemoved);
      release();
      await run.clock.settle();
      _expectBarred(run, _by(deviceRemoved));
      expect(run.device.paths, [_session, _session, _pair, _session]);
    },
  );

  test('is asked nothing after it was stopped in its turn', () async {
    final door = FakeDoor();
    final turn = Completer<void>();
    final run = await _open(
      door: door,
      link: door.link(),
      inTurn: <T>(run) async {
        await turn.future;
        return run();
      },
    );
    run.client.stop();
    turn.complete();
    await run.clock.settle();
    expect(run.device.paths, isEmpty);
  });
}

/// A store that refuses everything.
final class _KeepsNothing implements CredentialStore {
  @override
  Future<ClientKey> settle(String service, ClientKey offered) async =>
      throw StateError('no');
  @override
  Future<DeviceToken?> readToken(String service) async =>
      throw StateError('no');
  @override
  Future<void> writeToken(String service, DeviceToken token) async =>
      throw StateError('no');
}

void _inBrowser() {
  test('does not use the link when another tab let the browser in while the '
      'owner thought of a name', () async {
    final door = FakeDoor();
    final browser = FakeDevice(door, isBrowser: true);
    final link = door.link();
    final waits = await _open(device: browser, link: link, says: null);
    await _open(device: browser, link: link);
    waits.client.enter(_name);
    await waits.clock.settle();
    expect(waits.state.entry, isA<EntryAlreadyIn>());
    expect([browser.pairs.length, door.devices], [1, 1]);
  });

  test('does not say that the link is unused when its own request used '
      'it', () async {
    final door = FakeDoor();
    final browser = FakeDevice(door, isBrowser: true);
    // The cookie came, and the rest of the answer did not.
    final run = await _open(
      device: browser,
      through: _DoorOf((path, body, token, abort) async {
        final answer = await browser.post(
          path,
          body,
          token: token,
          abort: abort,
        );
        return path == _pair ? (status: answer.status, body: '') : answer;
      }),
      link: door.link(),
    );
    await run.clock.advance(reconnectFirstMs);
    expect(run.steps, ['naming', 'pairing', '', 'paired']);
    expect(browser.paths, [_session, _session, _pair, _session]);
  });

  test('that reloads in the middle is asked for the link again, and the same '
      'one lets it in', () async {
    final door = FakeDoor();
    final browser = FakeDevice(door, isBrowser: true);
    final link = door.link();
    final answer = door.holdNext(_pair);
    final first = await _open(device: browser, link: link);
    expect((first.state.entry! as EntryPairing).name, _name);
    first.client.stop();
    answer();
    final second = await _open(device: browser);
    _expectBarred(second, _by(EntryRefusalKnown.notPaired));
    final third = await _open(device: browser, link: link);
    expect(third.steps, _naming);
    expect([third.status, door.devices], [ConnectionStatus.live, 1]);
  });

  test('in two tabs at once lets the browser in once, and leaves it a cookie '
      'that is good', () async {
    final door = FakeDoor();
    final browser = FakeDevice(door, isBrowser: true);
    final link = door.link();
    var last = Future<void>.value();
    Future<T> inTurn<T>(Future<T> Function() run) {
      final mine = last.then((_) => run());
      last = mine.then((_) {}, onError: (_) {});
      return mine;
    }

    // The first tab's answer is slower than the whole of the second's.
    final answer = door.holdNext(_pair);
    final one = await _open(device: browser, link: link, inTurn: inTurn);
    final two = await _open(device: browser, link: link, inTurn: inTurn);
    expect(browser.paths, [_session, _session, _pair]);
    answer();
    for (var i = 0; i < 3; i++) {
      await two.clock.settle();
    }
    expect(
      [one.steps, two.steps],
      [
        _naming,
        ['alreadyIn'],
      ],
    );
    expect(door.devices, 1);
    expect((await _open(device: browser)).status, ConnectionStatus.live);
  });

  test('in two tabs that take no turns leaves the browser a cookie that is '
      'good, whichever answer comes last', () async {
    final door = FakeDoor();
    final browser = FakeDevice(door, isBrowser: true);
    final link = door.link();
    final release = door.holdNext(_pair);
    final first = await _open(device: browser, link: link);
    final second = await _open(device: browser, link: link);
    release(); // the credential that the second tab's took the place of
    await first.clock.settle();
    expect(
      [first.status, second.status],
      [ConnectionStatus.live, ConnectionStatus.live],
    );
    expect((await _open(device: browser)).status, ConnectionStatus.live);
    expect(door.devices, 1);
  });

  test('does not say that it got in when the browser keeps no cookie, nor asks '
      'for one for ever', () async {
    final door = FakeDoor();
    final browser = FakeDevice(door, isBrowser: true, keepsCookie: false);
    final run = await _open(device: browser, link: door.link());
    await run.clock.advance(10 * reconnectMaxMs);
    expect(run.steps, ['naming', 'pairing', 'barred ${BarredHere.notKept}']);
    expect([run.sockets, door.devices], [0, 1]);
    expect(browser.asked.length, lessThan(12));
  });
}

void _secrets() {
  for (final (how, times, before) in <(String, int, void Function(FakeDoor)?)>[
    ('let in', 1, null),
    ('refused', 1, (door) => door.restart()),
    ('answered late', 2, (door) => door.loseNext(_pair)),
    ('in already', 0, null),
  ]) {
    test('are in no text of the client nor of its errors, and go to the door '
        'alone, for a device that is $how', () async {
      final door = FakeDoor();
      final link = door.link();
      before?.call(door);
      final said = <String>[];
      late _Run run;
      await runZoned(
        () async {
          run = await _open(
            device: FakeDevice(door, isIn: how == 'in already'),
            link: link,
          );
          void look() {
            final state = run.state;
            said.addAll([
              '$state ${state.entry} ${state.pending} ${run.client}',
              '${run.device.store} $link',
            ]);
          }

          look();
          run.client.listen(look);
          await run.clock.advance(entrySaidMs + reconnectMaxMs);
        },
        zoneSpecification: ZoneSpecification(
          print: (_, _, _, line) => said.add(line),
        ),
      );
      final token = await run.device.store.readToken(FakeDevice.address.origin);
      expect(token == null, how == 'refused');
      for (final secret in [fakeCode, ?token?.value, run.device.key.value]) {
        expect(said.where((text) => text.contains(secret)), isEmpty);
      }
      final withCode = run.device.asked.where((a) => a.body.contains(fakeCode));
      expect(withCode.map((a) => a.path), List.filled(times, _pair));
      // The token goes beside a question about this device, never in one, and not with a code.
      for (final Knock(:path, :body, token: shown) in run.device.asked) {
        if (token != null) expect(body, isNot(contains(token.value)));
        if (path == _pair) expect(shown, isNull);
      }
    });
  }
}

void _realDoor() {
  Future<DoorServer> serve(
    int status, {
    Map<String, String> headers = const {},
    String body = '',
  }) async {
    final server = await DoorServer.serve(status, headers: headers, body: body);
    addTearDown(server.close);
    return server;
  }

  final token = DeviceToken('t' * 43);

  test('is on the host of its socket, and is asked by POST', () async {
    final said = refusedBody('linkUsed');
    final server = await serve(410, body: said);
    final door = httpDoor(server.address);
    expect(await door.post(_pair, 'a body', abort: Abort()), (
      status: 410,
      body: said,
    ));
    await door.post(_session, 'another', token: token, abort: Abort());
    expect(server.heard, [
      (
        method: 'POST',
        path: '/pair',
        type: 'application/json',
        authorization: null,
        body: 'a body',
      ),
      (
        method: 'POST',
        path: '/session',
        type: 'application/json',
        authorization: 'Bearer ${token.value}',
        body: 'another',
      ),
    ]);
  });

  for (final status in [301, 302, 303, 307, 308]) {
    test('is not followed by a $status to another place, which would get the '
        'code', () async {
      final other = await serve(200);
      final server = await serve(
        status,
        headers: {'location': '${httpOf(other.address)}'},
      );
      await expectLater(
        httpDoor(server.address)
            .post(_pair, fakeCode, token: token, abort: Abort()),
        throwsA(isNot(contains(fakeCode))),
      );
      expect(other.heard, isEmpty);
    });
  }

  test('is given up when nobody waits for it', () async {
    final server = await SilentServer.serve();
    addTearDown(server.close);
    final abort = Abort();
    final asked = httpDoor(server.address).post(_session, '', abort: abort);
    final failed = expectLater(asked, throwsA(anything));
    while (server.open == 0) {
      await Future<void>.delayed(const Duration(milliseconds: 5));
    }
    abort.give();
    await failed;
  });

  test('is not read past what an answer can be', () async {
    final server = await serve(200, body: 'a' * (1024 * 1024));
    await expectLater(
      httpDoor(server.address).post(_session, '', abort: Abort()),
      throwsA(anything),
    );
  });
}
