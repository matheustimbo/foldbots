// The real central service in a folder of its own, the network before it, and apps that talk to it.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:foldbots_client/foldbots_client.dart';
import 'package:test/test.dart';

/// For what must happen: long, because a loaded machine is slow and not wrong.
const _within = Duration(seconds: 30);

/// Runs [check] until it no longer fails.
Future<void> until(void Function() check, {Duration within = _within}) async {
  final waited = Stopwatch()..start();
  for (;;) {
    try {
      check();
      return;
    } on Object {
      if (waited.elapsed > within) rethrow;
    }
    await Future<void>.delayed(const Duration(milliseconds: 20));
  }
}

String _needed(String name) =>
    Platform.environment[name] ??
    (throw StateError('$name is not set. Run: mise run client-central'));

/// `foldbots-central --lab` over a store of its own: a seeded space, and bots that follow scripts.
final class Service {
  Service._(this._folder, this.wire);

  /// With [web], it serves the page in that folder too. [updates]: it has an updater, which the test plays.
  static Future<Service> start(
    String name, {
    String? web,
    bool updates = false,
  }) async {
    final folder = Directory('${_needed('FOLDBOTS_LAB')}/$name');
    await folder.create();
    await Process.run('chmod', ['700', folder.path]);
    final wire = await Wire.lay();
    final service = Service._(folder.path, wire);
    final updater = service.updater;
    if (updates) await updater.begin();
    addTearDown(() async {
      await service.end(ProcessSignal.sigkill);
      await wire.close();
    });
    final config = File(service._config);
    await config.writeAsString(
      jsonEncode({
        'store': '${folder.path}/store/central.db',
        'listen': '127.0.0.1:0',
        'space': 'Casa',
        'machine': 'torre',
        'web': ?web,
        if (updates) 'update': {'folder': updater.folder},
      }),
    );
    await Process.run('chmod', ['600', config.path]);
    await service.run();
    return service;
  }

  final String _folder;
  late final updater = Updater._('$_folder/update');

  /// The one address the apps know, whatever port the service gets when it starts again.
  final Wire wire;
  Process? _process;
  String get _config => '$_folder/config.json';

  Future<Process> _start(List<String> words) => Process.start(
    _needed('FOLDBOTS_CENTRAL_BIN'),
    words,
    environment: {'HOME': _folder, 'PATH': '/usr/bin:/bin'},
    includeParentEnvironment: false,
  );

  /// Starts it, over what the store holds.
  Future<void> run() async {
    final process = _process = await _start(['--config', _config, '--lab']);
    process.stderr.listen(stderr.add);
    final line = await _linesOf(process).first.timeout(_within);
    wire.leadsTo = int.parse(line.split(':').last);
  }

  Future<void> end(ProcessSignal signal) async {
    final process = _process;
    _process = null;
    if (process == null) return;
    process.kill(signal);
    await process.exitCode.timeout(
      _within,
      onTimeout: () {
        process.kill(ProcessSignal.sigkill);
        throw StateError('the service did not end by $signal');
      },
    );
  }

  /// One of the commands the owner types on the computer. Gives what it said.
  Future<String> command(List<String> words) async {
    final process = await _start([...words, '--config', _config]);
    process.stderr.listen(stderr.add);
    final said = await utf8.decodeStream(process.stdout);
    expect(await process.exitCode, 0, reason: words.first);
    return said;
  }

  /// The text of a new link, as the computer prints it, but for the port, which is the wire's.
  Future<String> link() async {
    final process = await _start(['pair', '--config', _config]);
    addTearDown(process.kill);
    unawaited(process.stderr.drain<void>());
    final line = await _linesOf(process).first.timeout(_within);
    final said = Uri.parse(line.split(' ').last);
    return said.replace(port: wire.port).toString();
  }

  /// The id of the device with this name, as the computer lists it.
  Future<String> idOf(String name) async {
    final all = await command(['devices']);
    return RegExp(
      '^${RegExp.escape(name)}.*\n +id (\\S+)\$',
      multiLine: true,
    ).firstMatch(all)!.group(1)!;
  }
}

/// The updater of the computer, which a test plays: the two files of docs/update-files.md.
final class Updater {
  Updater._(this.folder);
  final String folder;
  final _state = <String, String>{};

  static String _at(DateTime at) =>
      '${at.toUtc().toIso8601String().substring(0, 19)}Z';
  static String get now => _at(DateTime.now());

  /// The commits of the version that runs, and of a newer one.
  static final runs = 'a' * 40;
  static final offered = 'b' * 40;

  Future<void> begin() async {
    await Directory(folder).create();
    await Process.run('chmod', ['700', folder]);
    await says({
      'phase': 'idle',
      'order': '0',
      'running': '1',
      'running_commit': runs,
      'running_made': now,
      'looked': now,
      'offer': offered,
      'offer_made': now,
      'change1': 'Um bot em pausa volta mais rápido.',
      'more_changes': '0',
    });
  }

  /// Changes some lines of what it says. Null takes one away.
  Future<void> says(Map<String, String?> lines) async {
    for (final MapEntry(:key, :value) in {'since': now, ...lines}.entries) {
      value == null ? _state.remove(key) : _state[key] = value;
    }
    final file = File('$folder/state.new');
    await file.writeAsString(
      [
        'format=1',
        for (final e in _state.entries) '${e.key}=${e.value}',
        '',
      ].join('\n'),
    );
    await Process.run('chmod', ['600', file.path]);
    await file.rename('$folder/state');
  }

  /// Waits for an order of the service, and gives its lines.
  Future<Map<String, String>> order(String word) async {
    final asked = File('$folder/asked');
    var lines = <String, String>{};
    final waited = Stopwatch()..start();
    while (lines['word'] != word) {
      if (waited.elapsed > _within) throw StateError('no order to $word');
      await Future<void>.delayed(const Duration(milliseconds: 20));
      if (!asked.existsSync()) continue;
      lines = {
        for (final line in asked.readAsLinesSync())
          line.substring(0, line.indexOf('=')): line.substring(
            line.indexOf('=') + 1,
          ),
      };
    }
    return lines;
  }
}

Stream<String> _linesOf(Process process) =>
    process.stdout.transform(utf8.decoder).transform(const LineSplitter());

/// The network between the apps and the service. It carries bytes as they are, and can be cut.
final class Wire {
  Wire._(this._server) {
    _server.listen(_carry);
  }
  static Future<Wire> lay() async =>
      Wire._(await ServerSocket.bind(InternetAddress.loopbackIPv4, 0));

  final ServerSocket _server;
  final _open = <Socket>{};
  int leadsTo = 0;

  /// What the service says to an app from here on does not arrive.
  bool losesAnswers = false;
  late final int port = _server.port;

  Uri get address => Uri.parse('ws://127.0.0.1:$port/');

  Future<void> _carry(Socket app) async {
    unawaited(app.done.then((_) {}, onError: (_) {}));
    final Socket service;
    try {
      service = await Socket.connect(InternetAddress.loopbackIPv4, leadsTo);
    } on Object {
      // A service on its way out. On macOS the error is a bare OSError, which is no exception.
      app.destroy();
      return;
    }
    unawaited(service.done.then((_) {}, onError: (_) {}));
    _open.addAll([app, service]);
    void over() {
      _open.removeAll([app, service]);
      app.destroy();
      service.destroy();
    }

    app.listen(service.add, onError: (_) => over(), onDone: over);
    service.listen(
      (bytes) => losesAnswers ? null : app.add(bytes),
      onError: (_) => over(),
      // The app may be gone too, and then there is nobody left to tell.
      onDone: () =>
          unawaited(app.flush().then((_) => over(), onError: (_) => over())),
    );
  }

  /// Cuts every connection, with no goodbye.
  void cut() {
    for (final socket in _open.toList()) {
      socket.destroy();
    }
    _open.clear();
  }

  Future<void> close() async {
    await _server.close();
    cut();
  }
}

/// One run of an app on a device, whose store outlives it.
final class App {
  App._(this.client);

  /// Opens the app, by a link when there is one, and names the device when it is asked.
  static Future<App> open(
    Service service,
    CredentialStore store, {
    String? link,
    String name = 'Celular da Ana',
  }) async {
    final read = link == null ? null : readPairingLink(link)!;
    final address = read == null
        ? service.wire.address
        : serviceAddress(['/'], read.service)!;
    final credential = await DeviceCredential.open(store, address);
    final client = FoldClient(
      webSocketTransport(address, credential),
      entry: EntryOptions(
        door: httpDoor(address),
        credential: credential,
        name: name,
        link: read?.link,
      ),
    );
    addTearDown(client.stop);
    client.listen(() {
      if (client.state.entry is EntryNaming) {
        scheduleMicrotask(() => client.enter(name));
      }
    });
    client.start();
    return App._(client);
  }

  /// A new device, let in by a link of the computer.
  static Future<App> paired(Service service, {String name = 'Celular'}) async {
    final app = await open(
      service,
      MemoryCredentialStore(),
      link: await service.link(),
      name: name,
    );
    await app.isLive();
    return app;
  }

  final FoldClient client;
  ClientState get state => client.state;

  /// With what the service says of the device in what a failure shows.
  Future<void> isLive() => until(
    () => expect((state.status, barred), (ConnectionStatus.live, null)),
  );

  Barred? get barred => switch (state.entry) {
    EntryBarred(:final why) => why,
    _ => null,
  };

  List<Message> messages(ChannelId id) =>
      shownHistory(state, id)?.messages ?? const [];
  List<String> texts(ChannelId id) => [for (final m in messages(id)) m.text];

  /// Opens a conversation, and reads all of it.
  Future<void> show(ChannelId id) async {
    client.show(id);
    await until(() {
      if (state.histories[id]?.hasOlder ?? false) client.readOlder(id);
      expect(state.histories[id]?.hasOlder, isFalse);
    });
  }

  /// The request that waits in a conversation, once this app read all of it.
  Future<BotRequest> request(ChannelId id) async {
    BotRequest? read;
    await until(() {
      final asked = state.requests.singleWhere((r) => r.channelId == id);
      client.showRequest(asked.requestId);
      read = state.details[asked.requestId]?.request;
      expect(read, isNotNull);
    });
    return read!;
  }
}
