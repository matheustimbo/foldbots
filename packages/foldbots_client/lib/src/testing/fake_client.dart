import 'dart:typed_data';

import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import '../client.dart';
import '../files.dart';
import '../state.dart';
import '../transport.dart';
import 'samples.dart';

/// The real client over a connection that goes nowhere: a test puts the state in, and reads the
/// commands that came of what it did. No timer of it runs by itself, so none is left when a widget
/// test ends, and each change reaches the listeners at once.
///
/// ```dart
/// final client = FakeClient(aState(bots: [aBot('ada')], channels: [aChannel('c1', bots: ['ada'])]));
/// client.postMessage(const ChannelId('c1'), 'Hello');
/// expect(client.commandsOf<PostMessage>().single.text, 'Hello');
/// ```
final class FakeClient extends FoldClient {
  factory FakeClient([ClientState? state]) =>
      FakeClient._(_Timers(), state ?? aState());

  FakeClient._(this._timers, ClientState state)
    : super(
        _Nowhere(),
        setTimer: _timers.set,
        now: () => _timers.now,
        random: () => 0.5,
        publishMs: 0,
        origin: 'https://machine.example-tailnet.ts.net',
        newCommandId: _timers.nextId,
      ) {
    onMade(sentCommands.add);
    adopt(state, _Deaf());
  }

  final _Timers _timers;

  /// Every command made so far, with its id, in order. Those that wait for a connection too.
  final sentCommands = <CommandEnvelope>[];

  /// How often the app asked for another try at once.
  int triesAgain = 0;

  /// What was done to the client as an app is started and put away.
  bool isStarted = false;

  /// The bytes of each file that this client can get, and what comes of the others.
  final fileBytes = <FileId, Uint8List>{};
  FileTrouble fileTrouble = FileTrouble.notNow;

  /// The files that a screen asked for, each time it did.
  final filesAsked = <FileId>[];

  /// While this is set, a file that is asked for comes only when it completes.
  Future<void>? filesWait;

  @override
  Uint8List? fileHere(FileId id) => filesWait == null ? fileBytes[id] : null;

  @override
  Future<Uint8List> file(FileId id) async {
    filesAsked.add(id);
    await filesWait;
    return fileBytes[id] ?? (throw fileTrouble);
  }

  bool uploadFails = false;
  int _uploads = 0;
  @override
  Future<AttachmentRef> upload(Uint8List bytes) async {
    if (uploadFails) throw FileTrouble.notNow;
    final id = 'upload-${++_uploads}';
    fileBytes[FileId(id)] = bytes;
    return AttachmentRef(
      attachmentId: AttachmentId(id),
      mediaType: 'image/jpeg',
      sizeBytes: BigInt.from(bytes.length),
      sha256: '0' * 64,
    );
  }

  List<Command> get commands => [for (final e in sentCommands) e.command];
  List<C> commandsOf<C extends Command>() => commands.whereType<C>().toList();

  /// The id of the last command of a kind.
  CommandId idOf<C extends Command>() =>
      sentCommands.lastWhere((e) => e.command is C).commandId;

  /// Puts a state in the place of the one held. `client.state.copyWith(…)` changes a part of it.
  void put(ClientState state) => adopt(state, _Deaf());

  /// The service tells of an event.
  void event(Event event) => hear(
    EventEnvelope(
      seq: (state.position ?? BigInt.zero) + BigInt.one,
      at: _timers.at,
      event: event,
    ),
  );

  /// The service answers a command.
  void reply(CommandId commandId, Reply reply) =>
      hear(ReplyEnvelope(commandId: commandId, at: _timers.at, reply: reply));

  /// The service took it.
  void accept(CommandId commandId) =>
      reply(commandId, const CommandAccepted(alreadyApplied: false));

  /// The service refused it.
  void reject(CommandId commandId, CommandRejection reason) =>
      reply(commandId, CommandRejected(reason: reason));

  /// Time passes, and the timers that are due run: the wait after an answer, the time of a link. A
  /// command that a test leaves with no answer for 30 seconds ends the connection, as it would.
  void tick(int ms) => _timers.pass(ms);

  @override
  void start() => isStarted = true;
  @override
  void stop() => isStarted = false;

  /// This client has no link of its own: the name goes on as that of the device that comes in.
  @override
  bool enter(String called) {
    if (state.entry is! EntryNaming || !isDeviceName(called)) return false;
    put(state.copyWith(entry: (EntryPairing(called.trim()),)));
    return true;
  }

  @override
  void tryAgain() => triesAgain++;
}

final class _Timers {
  int now = 0;
  int _made = 0;
  final _due = <_Timer>[];

  /// The service's clock is the client's.
  Timestamp get at => Timestamp(
    DateTime.parse(sampleAt.value)
        .add(Duration(milliseconds: now))
        .toUtc()
        .toIso8601String(),
  );

  CommandId nextId() =>
      CommandId('command-${(++_made).toString().padLeft(20, '0')}');

  Cancel set(void Function() run, int ms) {
    final timer = _Timer(now + ms, run);
    _due.add(timer);
    return () => _due.remove(timer);
  }

  void pass(int ms) {
    final until = now + ms;
    for (;;) {
      final next = _due
          .where((t) => t.at <= until)
          .fold<_Timer?>(
            null,
            (first, t) => first == null || t.at < first.at ? t : first,
          );
      if (next == null) break;
      _due.remove(next);
      if (next.at > now) now = next.at;
      next.run();
    }
    now = until;
  }
}

final class _Timer {
  _Timer(this.at, this.run);
  final int at;
  final void Function() run;
}

final class _Deaf implements Connection {
  @override
  void send(String text) {}
  @override
  void close() {}
}

final class _Nowhere implements Transport {
  @override
  Future<Connection> connect(TransportHandlers handlers, Abort abort) async =>
      _Deaf();
}
