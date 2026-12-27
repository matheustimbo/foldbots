// A client over the stand-in service, with a clock moved by hand.
import 'dart:async';
import 'dart:convert';
import 'dart:math';

import 'package:foldbots_client/foldbots_client.dart';
import 'package:test/test.dart';

import 'clock.dart';
import 'scenario.dart';
import 'service.dart';
import 'updater.dart';

/// Lets a test see every text the client sends, by connection.
final class Wire implements Transport {
  Wire(this._transport);
  final Transport _transport;
  final sent = <List<String>>[];

  @override
  Future<Connection> connect(TransportHandlers handlers, Abort abort) async {
    final connection = await _transport.connect(handlers, abort);
    final texts = <String>[];
    sent.add(texts);
    return _Spied(connection, texts);
  }

  List<String> get all => [for (final texts in sent) ...texts];
}

final class _Spied implements Connection {
  _Spied(this._connection, this._texts);
  final Connection _connection;
  final List<String> _texts;
  @override
  void send(String text) {
    _texts.add(text);
    _connection.send(text);
  }

  @override
  void close() => _connection.close();
}

/// A network as slow as a frame says: each takes `ms(reply)` to arrive, one after the other, and
/// the client hears of none before all of it is there.
final class Slow implements Transport {
  Slow(this._transport, this._clock, this._ms);
  final Transport _transport;
  final Clock _clock;
  final int Function(String? reply) _ms;

  @override
  Future<Connection> connect(TransportHandlers handlers, Abort abort) {
    final waiting = <String>[];
    void next() {
      if (waiting.isEmpty) return;
      final text = waiting.first;
      final frame = jsonDecode(text) as Map<String, Object?>;
      final reply = frame['reply'] as Map<String, Object?>?;
      _clock.setTimer(() {
        handlers.frame(text);
        waiting.removeAt(0);
        next();
      }, _ms(reply?['type'] as String?));
    }

    return _transport.connect(
      TransportHandlers(
        frame: (text) {
          waiting.add(text);
          if (waiting.length == 1) next();
        },
        closed: handlers.closed,
      ),
      abort,
    );
  }
}

/// The types of the commands in these texts.
List<String> kindsIn(Iterable<String> texts) => [
  for (final text in texts)
    switch (jsonDecode(text)) {
      {'command': {'type': final String type}} => type,
      _ => throw FormatException('no command', text),
    },
];

/// All of a wait, and never past it.
double mostly() => 1 - pow(2, -52).toDouble();

/// What an app that starts again finds as it left it.
final class Memory {
  String? kept;

  /// The device does not take such a text, and keeps what it had.
  bool Function(String? text) refuses = (_) => false;

  /// The device cannot say now what it has.
  bool isUnreadable = false;

  /// A write waits until this ends.
  Completer<void>? waiting;
  KeptText get text => KeptText(
    read: () => isUnreadable ? throw const FormatException('unread') : kept,
    written: () => waiting?.future ?? Future.value(),
    write: (text) {
      if (!refuses(text)) kept = text;
    },
  );
}

final class Setup {
  Setup._(this.service, this.clock, this.wire, this._make);
  final FakeService service;
  final Clock clock;
  final Wire wire;
  final FoldClient Function() _make;

  /// The one that runs now.
  late FoldClient client = _make();

  /// The app starts again: another client, on what the first one kept.
  Future<void> load() async {
    client.stop();
    client = _make();
    await _start();
  }

  Future<void> _start() async {
    addTearDown(client.stop);
    client.start();
    await clock.settle();
  }

  ClientState get state => client.state;
  List<List<String>> get kinds => wire.sent.map(kindsIn).toList();
  List<Message>? messages([ChannelId id = bentoTalk]) =>
      shownHistory(state, id)?.messages;
  List<String>? texts([ChannelId id = bentoTalk]) =>
      messages(id)?.map((m) => m.text).toList();

  /// Under how many ids the commands of a kind came.
  int idsOf<C extends Command>() => {
    for (final CommandEnvelope(:command, :commandId) in service.commands)
      if (command is C) commandId,
  }.length;
}

/// [takes]: how long a frame takes to arrive. [before]: what the service does from the start.
Future<Setup> setUpClient({
  Seed? seed,
  double Function() random = mostly,
  int? version,
  Five five = const Five(),
  int Function(String? reply)? takes,
  KeptText? removed,
  Memory? newBot,
  Memory? newChannel,
  UpdateSeed? update,
  Memory? updatesSeen,
  bool arrived = false,
  void Function(FakeService service)? before,
}) async {
  final clock = Clock();
  final service = FakeService(
    seed ?? awaySpace(),
    clock: clock.now,
    schedule: clock.setTimer,
    version: version,
    five: five,
    update: update,
  );
  before?.call(service);
  final wire = Wire(takes == null ? service : Slow(service, clock, takes));
  final setup = Setup._(
    service,
    clock,
    wire,
    () => FoldClient(
      wire,
      setTimer: clock.setTimer,
      now: clock.now,
      random: random,
      removed: removed,
      newBot: newBot?.text,
      newChannel: newChannel?.text,
      updatesSeen: updatesSeen?.text,
      arrived: arrived,
    ),
  );
  await setup._start();
  return setup;
}
