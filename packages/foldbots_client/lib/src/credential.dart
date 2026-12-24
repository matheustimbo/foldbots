// Who this device is to the service, and what lets it in. The key is an identity, and not a login:
// the service gives a key one `clientId`, on every connection. The token is the login. It is good
// only beside the key it was given for. In a browser it is a cookie that no script reads, and here
// there is none.
import 'dart:async';
import 'dart:math';

import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import 'address.dart';

/// Where the app keeps both, in the device's own safe place. The app implements it.
///
/// Each service has a key and a token of its own. `service` is its origin, as
/// `https://machine.example-tailnet.ts.net`: keep both under it, and never give what is kept for one
/// service when another is asked for. Together they are the whole login, and whoever makes a link
/// chooses the service that it leads to.
abstract interface class CredentialStore {
  /// Gives the key it keeps for [service]. With none, it keeps [offered] first. Nobody else comes
  /// between the two.
  Future<ClientKey> settle(String service, ClientKey offered);

  /// The token it keeps for [service], or null.
  Future<DeviceToken?> readToken(String service);

  /// Keeps the token of [service] in place of the one before. Done only once it would still be there
  /// after the device lost its power, or it fails: the link that gave it is spent.
  Future<void> writeToken(String service, DeviceToken token);
}

/// For tests: it lasts as long as the object.
final class MemoryCredentialStore implements CredentialStore {
  final _keys = <String, ClientKey>{};
  final _tokens = <String, DeviceToken>{};

  @override
  Future<ClientKey> settle(String service, ClientKey offered) async =>
      _keys[service] ??= offered;
  @override
  Future<DeviceToken?> readToken(String service) async => _tokens[service];
  @override
  Future<void> writeToken(String service, DeviceToken token) async =>
      _tokens[service] = token;

  @override
  String toString() => 'MemoryCredentialStore(…)';
}

/// How long the app waits for its store before it goes on with a key of its own.
const keyWaitMs = 15000;
const _turnMs = 1000;

final _keyShape = RegExp('^[A-Za-z0-9_-]{$clientKeyMin,$clientKeyMax}\$');
bool isClientKey(String? kept) => kept != null && _keyShape.hasMatch(kept);

/// 256 random bits in hexadecimal.
ClientKey drawnKey() {
  final random = Random.secure();
  return ClientKey(
    [
      for (var i = 0; i < 32; i++)
        random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ].join(),
  );
}

/// The credential of this device at one service, as the client uses it.
final class DeviceCredential {
  DeviceCredential._(
    this._store,
    this._service,
    this.key,
    this._token, {
    required this.isKept,
  });

  /// A key with nothing to keep it, for a service that is asked nothing before the socket opens.
  DeviceCredential.ofKey(this.key)
    : _store = null,
      _service = null,
      _token = null,
      isKept = false;

  /// Reads from the store what it keeps for the service at [address], that of its socket or of its
  /// page, and gives the store a key when it has none for it.
  static Future<DeviceCredential> open(
    CredentialStore store,
    Uri address,
  ) async {
    final service = httpOf(address).origin;
    final own = drawnKey();
    final waited = Completer<Never>();
    // In turns, for an app may stand still (a phone put away) and hear its timers before the
    // store's answer. However long that was, it is one turn.
    var left = keyWaitMs ~/ _turnMs;
    final turns = Timer.periodic(const Duration(milliseconds: _turnMs), (_) {
      if (--left == 0) {
        waited.completeError(TimeoutException('the store never answered'));
      }
    });
    Future<DeviceCredential> read() async {
      final key = await store.settle(service, own);
      if (!isClientKey(key.value)) throw const FormatException('no key');
      return DeviceCredential._(
        store,
        service,
        key,
        await store.readToken(service),
        isKept: true,
      );
    }

    try {
      return await Future.any([read(), waited.future]);
    } on Object {
      // A device may refuse to keep anything, or have no room left.
      return DeviceCredential._(null, service, own, null, isKept: false);
    } finally {
      turns.cancel();
    }
  }

  final CredentialStore? _store;

  /// The origin of the service it is for. Null for a key alone.
  final String? _service;

  /// What the client offers on every connection.
  final ClientKey key;

  /// False when the store kept nothing: the key is of this run alone, and gone with it.
  final bool isKept;
  DeviceToken? _token;

  /// What lets the device in. Null in a browser, and before it was paired.
  DeviceToken? get token => _token;

  /// Keeps the token a link gave. Returns whether it is kept.
  Future<bool> keep(DeviceToken token) async {
    final (store, service) = (_store, _service);
    if (store == null || service == null) return false;
    try {
      await store.writeToken(service, token);
    } on Object {
      return false;
    }
    _token = token;
    return true;
  }

  /// Reads the token that the store keeps now. Returns whether it is another than the one held.
  Future<bool> readAgain() async {
    final (store, service) = (_store, _service);
    if (store == null || service == null) return false;
    try {
      final token = await store.readToken(service);
      if (token == null || token == _token) return false;
      _token = token;
      return true;
    } on Object {
      return false;
    }
  }

  /// Throws when it is for another service than the one at [address], which is not to see it.
  void checkIsFor(Uri address) {
    if (_service != null && _service != httpOf(address).origin) {
      throw ArgumentError('the credential is for another service');
    }
  }

  @override
  String toString() => 'DeviceCredential(…)';
}
