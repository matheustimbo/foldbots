// The service's door in memory: `POST /pair` and `POST /session` as the contract says them
// (crates/client-contract/src/entry.rs), read and written with the contract's own codec. The port
// of apps/web/mock/door.ts, for a device that keeps its own token too.
import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:foldbots_client/foldbots_client.dart';

/// A code of the right shape that is plainly nobody's.
final fakeCode = 'C' * 22;

/// Why a device is no longer in.
const deviceRemoved = EntryRefusalKnown.deviceRemoved;
const deviceExpired = EntryRefusalKnown.deviceExpired;

final class _Link {
  bool over = false;

  /// The device it let in.
  ({ClientKey key, _Device device})? used;
}

final class _Device {
  _Device(this.key);
  final ClientKey key;

  /// Null while it is in.
  EntryRefusal? gone;
}

const _status = <EntryRefusal, int>{
  EntryRefusalKnown.linkUnknown: 404,
  EntryRefusalKnown.linkUsed: 410,
  EntryRefusalKnown.linkExpired: 410,
  EntryRefusalKnown.tooManyDevices: 409,
  EntryRefusalKnown.tooManyAttempts: 429,
  EntryRefusalKnown.invalid: 400,
  EntryRefusalKnown.notPaired: 401,
  EntryRefusalKnown.deviceRemoved: 401,
  EntryRefusalKnown.deviceExpired: 401,
};

String refusedBody(String why) => jsonEncode({'reason': why});

DoorAnswer _refuse(EntryRefusal reason) =>
    (status: _status[reason] ?? 400, body: refusedBody('${reason.toJson()}'));

typedef _Special = ({
  DoorPath path,
  Future<DoorAnswer> Function(DoorAnswer Function() serve) run,
});

final class FakeDoor {
  final _links = <String, _Link>{};
  final _devices = <DeviceToken, _Device>{};
  final _next = <_Special>[];
  int _tokens = 0;
  (DoorAnswer?,)? _always;

  /// The space has as many devices as it takes.
  bool full = false;

  /// Ten wrong codes came in the last minute.
  bool guessed = false;

  /// Opens a link, as the computer's command does. The one before ends, and one that was used still
  /// answers a repeat.
  Link link([String? code]) {
    for (final link in _links.values) {
      if (link.used == null) link.over = true;
    }
    _links[code ?? fakeCode] = _Link();
    return Link(code ?? fakeCode);
  }

  /// The time of every link is over.
  void endLinks() {
    for (final link in _links.values) {
      link.over = true;
    }
  }

  /// The service starts again: its links were in its memory alone.
  void restart() => _links.clear();

  /// Every device leaves.
  void leave(EntryRefusal why) {
    for (final device in _devices.values) {
      device.gone = why;
    }
  }

  /// The devices authorised now.
  int get devices =>
      _devices.values.where((d) => d.gone == null).toSet().length;

  /// Every request is answered with this, or by none when it is null.
  void answersOnly(DoorAnswer? answer) => _always = (answer,);

  /// The door answers again.
  void answersAgain() => _always = null;

  /// The next request of a path is served, and its answer lost.
  void loseNext(DoorPath path) => _next.add((
    path: path,
    run: (serve) async {
      serve();
      throw StateError('the answer was lost');
    },
  ));

  /// The next request of a path is served now, and its answer waits for the function this returns.
  void Function() holdNext(DoorPath path) {
    final wait = Completer<void>();
    _next.add((
      path: path,
      run: (serve) async {
        final answer = serve();
        await wait.future;
        return answer;
      },
    ));
    return () => wait.isCompleted ? null : wait.complete();
  }

  /// A credential for a device that is authorised already, with this key.
  DeviceToken credentialOf(ClientKey key) => _credential(_Device(key));

  DeviceToken _credential(_Device device) {
    // One use each, and nothing like the shape of a real one.
    final token = DeviceToken('token-${_tokens++}-'.padRight(43, 'T'));
    _devices[token] = device;
    return token;
  }

  /// A request of a device that shows [token]. Gives also the token that the answer brings.
  Future<(DoorAnswer, DeviceToken?)> _serve(
    DoorPath path,
    String body,
    DeviceToken? token,
    Abort abort,
  ) async {
    DeviceToken? given;
    DoorAnswer serve() {
      if (_always case (final answer,)) {
        return answer ?? (throw StateError('no answer'));
      }
      if (path == DoorPath.session) return _session(body, token);
      final (answer, made) = _pair(body);
      given = made;
      return answer;
    }

    final at = _next.indexWhere((n) => n.path == path);
    final special = at < 0 ? null : _next.removeAt(at);
    final gaveUp = Completer<DoorAnswer>();
    abort.onGiven(() {
      if (!gaveUp.isCompleted) gaveUp.completeError(StateError('given up'));
    });
    final answer = await Future.any([
      special == null ? Future.sync(serve) : special.run(serve),
      gaveUp.future,
    ]);
    return (answer, given);
  }

  DoorAnswer _session(String body, DeviceToken? token) {
    final SessionRequest(:key) = SessionRequest.fromText(body);
    final device = _devices[token];
    if (device == null || device.key != key) {
      return _refuse(EntryRefusalKnown.notPaired);
    }
    return switch (device.gone) {
      null => (status: 204, body: ''),
      final gone => _refuse(gone),
    };
  }

  (DoorAnswer, DeviceToken?) _pair(String body) {
    (DoorAnswer, DeviceToken?) no(EntryRefusal why) => (_refuse(why), null);
    final PairRequest(:code, :key) = PairRequest.fromText(body);
    final link = _links[code.value];
    if (link == null) {
      return no(
        guessed
            ? EntryRefusalKnown.tooManyAttempts
            : EntryRefusalKnown.linkUnknown,
      );
    }
    final used = link.used;
    final isAgain =
        used != null &&
        !link.over &&
        used.key == key &&
        used.device.gone == null;
    if (used != null && !isAgain) return no(EntryRefusalKnown.linkUsed);
    if (link.over) return no(EntryRefusalKnown.linkExpired);
    if (full && !isAgain) return no(EntryRefusalKnown.tooManyDevices);
    final device =
        used?.device ??
        _devices.values
            .where((d) => d.key == key && d.gone == null)
            .firstOrNull ??
        _Device(key);
    // A new credential takes the place of the one before.
    _devices.removeWhere((_, whose) => identical(whose, device));
    link.used = (key: key, device: device);
    final token = _credential(device);
    return (
      (
        status: 200,
        body: jsonEncode(
          PairAnswer(
            clientId: const ClientId('client-this-device'),
            token: token,
          ).toJson(),
        ),
      ),
      token,
    );
  }
}

/// What arrived at the door from one device.
typedef Knock = ({DoorPath path, String body, DeviceToken? token});

/// A device, as its door sees it over several runs of the app. The app of a phone keeps the token
/// itself. In a browser it is a cookie, out of reach of the page and shared by its tabs.
final class FakeDevice implements Door {
  FakeDevice(
    this._door, {
    ClientKey? key,
    bool isIn = false,
    this.isBrowser = false,
    this.keepsCookie = true,
  }) : key = key ?? ClientKey('k' * 22) {
    final token = isIn ? _door.credentialOf(this.key) : null;
    if (isBrowser) _cookie = token;
    unawaited(store.settle(address.origin, this.key));
    if (token != null && !isBrowser) {
      unawaited(store.writeToken(address.origin, token));
    }
  }
  final FakeDoor _door;
  final ClientKey key;
  final bool isBrowser;
  final bool keepsCookie;

  /// Where the service of the door is.
  static final address = Uri.parse('https://machine.example-tailnet.ts.net');
  final CredentialStore store = MemoryCredentialStore();
  DeviceToken? _cookie;
  final asked = <Knock>[];

  /// The files that the service has, and what it answers first instead, a status for each question.
  final files = <FileId, Uint8List>{};
  final fileAnswers = <int>[];
  final filesAsked = <({FileRequest request, DeviceToken? token})>[];

  @override
  Future<FileAnswer> file(
    String body, {
    DeviceToken? token,
    required Abort abort,
  }) async {
    final request = FileRequest.fromText(body);
    filesAsked.add((request: request, token: token));
    if (fileAnswers.isNotEmpty) {
      return (status: fileAnswers.removeAt(0), bytes: Uint8List(0));
    }
    final bytes = files[request.fileId];
    return (status: bytes == null ? 404 : 200, bytes: bytes ?? Uint8List(0));
  }

  List<DoorPath> get paths => [for (final a in asked) a.path];
  List<Knock> get pairs => [
    for (final a in asked)
      if (a.path == DoorPath.pair) a,
  ];

  @override
  Future<DoorAnswer> post(
    DoorPath path,
    String body, {
    DeviceToken? token,
    required Abort abort,
  }) async {
    asked.add((path: path, body: body, token: token));
    final (answer, given) = await _door._serve(
      path,
      body,
      isBrowser ? _cookie : token,
      abort,
    );
    if (!isBrowser || given == null) return answer;
    if (keepsCookie) _cookie = given;
    final read = jsonDecode(answer.body) as Map<String, Object?>
      ..remove('token');
    return (status: answer.status, body: jsonEncode(read));
  }
}
