// One address leads to one service after the other, as the end of a tunnel does, while the app is open.
// What was asked of the first is not for the second: the `clientId` that each gives this device says
// which one it is.
import 'dart:async';

import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/src/bots.dart'
    show decodeKept, decodeKeptChannel, encodeKept, encodeKeptChannel;
import 'package:test/test.dart';

import 'support/clock.dart';
import 'support/scenario.dart';
import 'support/service.dart';
import 'support/setup.dart' show Memory, mostly;

/// An address, and the service that is behind it now.
final class _Address implements Transport {
  _Address(this.leadsTo);
  FakeService leadsTo;

  /// Hears of each text as it goes.
  void Function(String text)? sends;

  @override
  Future<Connection> connect(TransportHandlers handlers, Abort abort) async =>
      _Heard(await leadsTo.connect(handlers, abort), this);
}

final class _Heard implements Connection {
  _Heard(this._connection, this._address);
  final Connection _connection;
  final _Address _address;
  @override
  void send(String text) {
    _address.sends?.call(text);
    _connection.send(text);
  }

  @override
  void close() => _connection.close();
}

final class _Run {
  /// [beside]: another copy of the app on the same device.
  _Run({_Run? beside})
    : newBot = beside?.newBot ?? Memory(),
      newChannel = beside?.newChannel ?? Memory();
  final clock = Clock();
  final Memory newBot;
  final Memory newChannel;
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

  /// What an app of before left as it closed: a bot and a channel with no answer, and no word of the
  /// service that they were asked of. [isBare]: the channel is the command alone.
  Future<void> leaveOld({bool isBare = false}) async {
    await start();
    await ask();
    client.stop();
    first.loseHeld();
    final (:draft, :asked) = decodeKept(newBot.kept);
    newBot.kept = encodeKept((
      draft: draft,
      asked: (text: asked!.text, clientId: null),
    ));
    final text = decodeKeptChannel(newChannel.kept)!.text;
    newChannel.kept = isBare
        ? text
        : encodeKeptChannel((text: text, clientId: null));
    first.commands.clear();
  }

  /// The app starts, and what the service answers of its space is on its way.
  Future<void> startUnread(FakeService service) async {
    address.leadsTo = service..hold(CommandReadState);
    await start();
    expect(client.state.pending.values.whereType<MakeBot>(), hasLength(1));
  }

  Future<void> readSpace() async {
    address.leadsTo.letGo();
    await clock.advance(reconnectMaxMs);
    expect(client.state.status, ConnectionStatus.live);
  }

  /// Neither was sent, and the owner sees so, with what they filled in.
  void expectOldEnded() {
    expect(_asked(address.leadsTo), isEmpty);
    const ended = Failed(Unheard.noAnswer);
    expect(client.state.making?.status, ended);
    expect(client.state.draft?.name, 'Nuno');
    expect(client.state.channelActs[null]?.status, ended);
  }

  (ClientId?, ClientId?) get keptAs => (
    decodeKept(newBot.kept).asked?.clientId,
    decodeKeptChannel(newChannel.kept)?.clientId,
  );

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

  group('a request that an app of before kept with no word of its service', () {
    for (final isBare in [false, true]) {
      test('is of the one that takes it, which is written before it goes, '
          'and of no other: ${isBare ? 'bare' : 'with no id'}', () async {
        final run = _Run();
        await run.leaveOld(isBare: isBare);
        run.first
          ..hold(MakeBot)
          ..hold(MakeChannel);
        final asItWent = <Object>[];
        run.address.sends = (text) {
          if (text.contains('"makeBot"') || text.contains('"makeChannel"')) {
            asItWent.add(run.keptAs);
          }
        };
        await run.start();
        expect(asItWent, List.filled(2, (thisClient, thisClient)));
        expect(decodeKept(run.newBot.kept).draft?.name, 'Nuno');
        run.client.stop(); // no answer came

        run.address.leadsTo = run.second;
        await run.start();
        run.expectOldEnded();
        expect(decodeKept(run.newBot.kept).draft?.name, 'Nuno');
        expect(run.keptAs, (null, null));
        expect(run.newChannel.kept, isNull);
      });
    }

    test('does not go to another by a second copy that read it before, which '
        'leaves what is kept', () async {
      final one = _Run();
      await one.leaveOld();
      final other = _Run(beside: one);
      await other.startUnread(other.second);
      one.first
        ..hold(MakeBot)
        ..hold(MakeChannel);
      await one.start();
      expect(_asked(one.first), hasLength(2));
      final kept = (one.newBot.kept, one.newChannel.kept);

      await other.readSpace();
      other.expectOldEnded();
      expect((one.newBot.kept, one.newChannel.kept), kept);
      expect(one.keptAs, (thisClient, thisClient));
    });

    test('goes by both copies to the same one, and whoever hears the answer '
        'takes it away', () async {
      final one = _Run();
      await one.leaveOld();
      final other = _Run(beside: one);
      await other.startUnread(other.first);
      one.first
        ..hold(MakeBot)
        ..hold(MakeChannel);
      await one.start();
      one.client.stop();
      await other.readSpace();
      expect(_asked(other.first), hasLength(2));
      expect((one.newBot.kept, one.newChannel.kept), (null, null));
    });

    test('does not go once it is no longer kept', () async {
      final run = _Run();
      await run.leaveOld();
      await run.startUnread(run.first);
      run.newBot.kept = null;
      run.newChannel.kept = null;
      await run.readSpace();
      run.expectOldEnded();
      expect(run.keptAs, (null, null));
    });

    test('nor takes the place of a newer one', () async {
      final run = _Run();
      await run.leaveOld();
      await run.startUnread(run.first);
      final newer = _Run(beside: run);
      run.newBot.kept = null;
      run.newChannel.kept = null;
      await newer.start();
      await newer.ask();
      final kept = (run.newBot.kept, run.newChannel.kept);
      expect(newer.keptAs, (thisClient, thisClient));
      await run.readSpace();
      run.expectOldEnded();
      expect((run.newBot.kept, run.newChannel.kept), kept);
    });

    test('does not go when its service cannot be written, and what was '
        'filled in stays', () async {
      final run = _Run();
      await run.leaveOld();
      bool refuses(String? text) => text?.contains('"clientId"') ?? false;
      run.newBot.refuses = refuses;
      run.newChannel.refuses = refuses;
      await run.start();
      run.expectOldEnded();
      expect(decodeKept(run.newBot.kept).draft?.name, 'Nuno');
      expect(decodeKept(run.newBot.kept).asked, isNull);
      expect(run.newChannel.kept, isNull);
    });
  });

  group('an old request', () {
    test('that another copy sent and had answered shows as made', () async {
      final one = _Run();
      await one.leaveOld();
      final other = _Run(beside: one);
      other.first.refuseConnections(refuse: true);
      await other.start();
      expect(other.client.state.making?.status, isA<Sending>());
      await one.start();
      expect(one.client.state.making?.status, isA<Accepted>());
      expect((one.newBot.kept, one.newChannel.kept), (null, null));

      other.address.leadsTo = one.first;
      one.first.commands.clear();
      await other.clock.advance(reconnectMaxMs);
      expect(other.client.state.status, ConnectionStatus.live);
      expect(other.client.state.making?.status, isA<Accepted>());
      expect(other.client.state.draft, isNull);
      expect(other.client.state.channelActs[null]?.status, isA<Accepted>());
      expect(_asked(one.first), isEmpty);
      expect((one.newBot.kept, one.newChannel.kept), (null, null));
    });

    for (final isTaken in [true, false]) {
      test('waits until its service is written: '
          '${isTaken ? 'it was' : 'it was not'}', () async {
        final run = _Run();
        await run.leaveOld();
        final old = (run.newBot.kept, run.newChannel.kept);
        final waiting = Completer<void>();
        run.newBot.waiting = waiting;
        run.newChannel.waiting = waiting;
        await run.start();
        expect(run.client.state.status, ConnectionStatus.live);
        expect(_asked(run.first), isEmpty);
        // Nor on another connection.
        run.first.dropConnections();
        await run.clock.advance(reconnectMaxMs);
        expect(run.client.state.status, ConnectionStatus.live);
        expect(_asked(run.first), isEmpty);
        expect(run.client.state.making?.status, isA<Sending>());

        if (!isTaken) {
          run.newBot.kept = old.$1;
          run.newChannel.kept = old.$2;
          bool refuses(String? text) => text?.contains('"clientId"') ?? false;
          run.newBot.refuses = refuses;
          run.newChannel.refuses = refuses;
        }
        waiting.complete();
        await run.clock.settle();
        if (isTaken) {
          expect(_asked(run.first), hasLength(2));
          expect(run.client.state.making?.status, isA<Accepted>());
        } else {
          run.expectOldEnded();
          expect(decodeKept(run.newBot.kept).draft?.name, 'Nuno');
          expect(run.keptAs, (null, null));
        }
      });
    }

    test('waits while the device cannot say what it keeps, and is not '
        'ended', () async {
      final run = _Run();
      await run.leaveOld();
      await run.startUnread(run.first);
      final old = (run.newBot.kept, run.newChannel.kept);
      run.newBot.isUnreadable = true;
      run.newChannel.isUnreadable = true;
      run.first.letGo();
      await run.clock.settle();
      expect(run.client.state.status, ConnectionStatus.live);
      expect(run.client.state.making?.status, isA<Sending>());
      expect(run.client.losesOnClosing, isTrue);
      expect(_asked(run.first), isEmpty);
      expect((run.newBot.kept, run.newChannel.kept), old);
      run.newBot.isUnreadable = false;
      run.newChannel.isUnreadable = false;
      await run.clock.advance(5000);
      expect(_asked(run.first), hasLength(2));
      expect(run.client.state.making?.status, isA<Accepted>());
    });
  });

  test('a bot that ends because another service answers leaves the draft that '
      'another copy typed since', () async {
    final run = _Run();
    await run.start();
    await run.ask();
    final (:draft, asked: _) = decodeKept(run.newBot.kept);
    final newer = run.newBot.kept = encodeKept((
      draft: draft!.copyWith(name: 'Lia'),
      asked: null,
    ));
    await run.move(run.second);
    expect(run.client.state.making?.status, const Failed(Unheard.noAnswer));
    expect(run.newBot.kept, newer);
    expect(run.client.losesOnClosing, isTrue);
  });
}
