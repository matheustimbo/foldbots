// One address leads to one service after the other, as the end of a tunnel does, while the app is open.
// What was asked of the first is not for the second: the `clientId` that each gives this device says
// which one it is.
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/src/bots.dart'
    show decodeKept, decodeKeptChannel;
import 'package:test/test.dart';

import 'support/clock.dart';
import 'support/scenario.dart';
import 'support/service.dart';
import 'support/setup.dart' show Memory, mostly;

/// An address, and the service that is behind it now.
final class _Address implements Transport {
  _Address(this.leadsTo);
  FakeService leadsTo;

  @override
  Future<Connection> connect(TransportHandlers handlers, Abort abort) =>
      leadsTo.connect(handlers, abort);
}

final class _Run {
  final clock = Clock();
  final newBot = Memory();
  final newChannel = Memory();
  late final first = _service(thisClient);
  late final second = _service(const ClientId('client-of-another-service'));
  late final address = _Address(first);
  late FoldClient client;

  FakeService _service(ClientId clientId) => FakeService(
    awaySpace(),
    clock: clock.now,
    schedule: clock.setTimer,
    clientId: clientId,
    five: const Five(
      abilities: [
        AbilityKnown.makeBots,
        AbilityKnown.existingFolders,
        AbilityKnown.channels,
      ],
    ),
  );

  Future<void> start() async {
    client = FoldClient(
      address,
      setTimer: clock.setTimer,
      now: clock.now,
      random: mostly,
      newBot: newBot.text,
      newChannel: newChannel.text,
    );
    addTearDown(client.stop);
    client.start();
    await clock.settle();
  }

  /// A bot, a channel and a message that the first service does not answer.
  Future<void> ask() async {
    for (final type in [MakeBot, MakeChannel, PostMessage]) {
      first.hold(type);
    }
    askForAll();
    await clock.settle();
  }

  void askForAll() {
    askForBot();
    client.openChannel(null);
    client.changeChannel(
      (d) => d.copyWith(name: 'abertura', botIds: const [bento, coral]),
    );
    expect(client.saveChannel(), isTrue);
    client.postMessage(bentoTalk, 'Oi');
  }

  /// The second service answers now, and said who this device is there. Its state is not read, so the
  /// screen still shows the space of the first.
  Future<void> greet() async {
    second.hold(CommandReadState);
    first.dropConnections();
    address.leadsTo = second;
    await clock.advance(reconnectMaxMs);
    expect(client.state.clientId, second.clientId);
    expect(client.state.status, isNot(ConnectionStatus.live));
  }

  /// Nothing says "sending" for ever, and what the owner filled in and wrote is there.
  void expectEnded() {
    const ended = Failed(Unheard.noAnswer);
    final state = client.state;
    expect(state.status, ConnectionStatus.live);
    expect(state.pending, isEmpty);
    expect(state.making?.status, ended);
    expect(state.draft?.name, 'Nuno');
    expect(state.channelActs[null]?.status, ended);
    final sent = state.outgoing.single;
    expect((sent.text, sent.status), ('Oi', ended));
    expect(decodeKept(newBot.kept).draft?.name, 'Nuno');
    expect(decodeKept(newBot.kept).asked, isNull);
    expect(newChannel.kept, isNull);
    expect(client.takeBack(sent.textId), 'Oi');
  }

  void askForBot() {
    client.openDraft();
    client.changeDraft((d, _) => d.copyWith(name: 'Nuno', job: 'Textos'));
    expect(client.makeBot(), isTrue);
  }

  /// The connection ends, and the address leads to [service] once [retries] of them failed.
  Future<void> move(FakeService service, {int retries = 0}) async {
    first.refuseConnections(refuse: true);
    first.dropConnections();
    for (var i = 0; i < retries; i++) {
      await clock.advance(reconnectMaxMs);
    }
    first.refuseConnections(refuse: false);
    address.leadsTo = service;
    await clock.advance(reconnectMaxMs);
    expect(client.state.status, ConnectionStatus.live);
  }
}

List<Command> _asked(FakeService service) => [
  for (final CommandEnvelope(:command) in service.commands)
    if (command is MakeBot || command is MakeChannel || command is PostMessage)
      command,
];

void main() {
  for (final retries in [0, 3]) {
    test('what the first was asked never goes to the second, after $retries '
        'failed tries', () async {
      final run = _Run();
      await run.start();
      await run.ask();
      expect(_asked(run.first), hasLength(3));
      await run.move(run.second, retries: retries);
      await run.clock.advance(reconnectMaxMs);
      expect(_asked(run.second), isEmpty);

      run.expectEnded();
    });
  }

  test('nor what is asked on the screen of the first once the second said who '
      'this device is', () async {
    final run = _Run();
    await run.start();
    await run.greet();
    run.askForAll();
    final last = channelById(run.client.state, bentoTalk)!.lastMessage!;
    run.client.markRead(bentoTalk, last.messageId);
    run.second.letGo();
    await run.clock.advance(reconnectMaxMs);
    expect(_asked(run.second), isEmpty);
    expect(run.second.received<MarkRead>(), isEmpty);
    run.expectEnded();
  });

  for (final isSame in [true, false]) {
    test(
      'nor what is asked after the second went away before its state was '
      'read: ${isSame ? 'the first gets it' : 'the second does not'}',
      () async {
        final run = _Run();
        await run.start();
        await run.greet();
        run.second.refuseConnections(refuse: true);
        run.second.dropConnections();
        await run.clock.settle();
        run.askForAll();
        await run.clock.advance(reconnectMaxMs);
        run.second
          ..loseHeld()
          ..letGo()
          ..refuseConnections(refuse: false);
        final next = isSame ? run.first : run.second;
        run.address.leadsTo = next;
        await run.clock.advance(2 * reconnectMaxMs);
        expect(_asked(next), hasLength(isSame ? 3 : 0));
        if (!isSame) run.expectEnded();
      },
    );
  }

  test('nor what was asked and kept then, as the app starts again', () async {
    final run = _Run();
    await run.start();
    await run.greet();
    run.askForAll();
    expect(decodeKept(run.newBot.kept).asked?.clientId, thisClient);
    expect(decodeKeptChannel(run.newChannel.kept)?.clientId, thisClient);
    run.client.stop();
    run.second
      ..loseHeld()
      ..letGo();
    await run.start();
    await run.clock.advance(reconnectMaxMs);
    expect(run.client.state.status, ConnectionStatus.live);
    expect(_asked(run.second), isEmpty);
    expect(run.client.state.draft?.name, 'Nuno');
    expect(decodeKept(run.newBot.kept).asked, isNull);
    expect(run.newChannel.kept, isNull);
  });

  test('nor what the owner read while there was no connection', () async {
    for (final isSame in [true, false]) {
      final run = _Run();
      await run.start();
      final last = channelById(run.client.state, bentoTalk)!.lastMessage!;
      run.first.refuseConnections(refuse: true);
      run.first.dropConnections();
      run.client.markRead(bentoTalk, last.messageId);
      final next = isSame ? run.first : run.second;
      await run.move(next);
      expect([
        for (final CommandEnvelope(:command) in next.commands)
          if (command is MarkRead) command,
      ], hasLength(isSame ? 1 : 0));
    }
  });

  test('all of it goes again to the same service', () async {
    final run = _Run();
    await run.start();
    await run.ask();
    await run.move(run.first);
    expect(_asked(run.first), hasLength(6));
  });

  for (final isSame in [false, true]) {
    test('what was asked with no connection, and kept, '
        '${isSame ? 'goes to the same service' : 'does not go to another'} '
        'as the app starts again', () async {
      final run = _Run();
      await run.start();
      run.first.refuseConnections(refuse: true);
      run.first.dropConnections();
      run.askForBot();
      run.client.openChannel(null);
      run.client.changeChannel(
        (d) => d.copyWith(name: 'abertura', botIds: const [bento, coral]),
      );
      expect(run.client.saveChannel(), isTrue);
      run.client.stop();
      run.first.refuseConnections(refuse: false);

      final next = isSame ? run.first : run.second;
      run.address.leadsTo = next;
      await run.start();
      await run.clock.advance(reconnectMaxMs);
      expect(_asked(next), hasLength(isSame ? 2 : 0));
      expect(run.newChannel.kept, isNull);
      if (!isSame) {
        expect(run.client.state.draft?.name, 'Nuno');
        expect(run.newBot.kept, contains('Nuno'));
        expect(decodeKept(run.newBot.kept).asked, isNull);
      }
    });
  }
}
