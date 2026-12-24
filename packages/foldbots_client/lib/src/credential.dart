// Who this device is to the service, and what lets it in. The key is an identity, and not a login:
// the service gives a key one `clientId`, on every connection. The token is the login. It is good
// only beside the key it was given for. In a browser it is a cookie that no script reads, and here
// there is none.
import 'dart:async';
import 'dart:math';

import 'package:foldbots_client_contract/foldbots_client_contract.dart';

/// Where the app keeps both, in the device's own safe place. The app implements it.
abstract interface class CredentialStore {
  /// Gives the key it keeps. With none, it keeps [offered] first. Nobody else comes between the two.
  Future<ClientKey> settle(ClientKey offered);

  /// The token it keeps, or null.
  Future<DeviceToken?> readToken();

  /// Keeps the token in place of the one before. Done only once it would still be there after the
  /// device lost its power, or it fails: the link that gave it is spent.
  Future<void> writeToken(DeviceToken token);
}

/// For tests: it lasts as long as the object.
final class MemoryCredentialStore implements CredentialStore {
  MemoryCredentialStore({this._key, this._token});
  ClientKey? _key;
  DeviceToken? _token;

  @override
  Future<ClientKey> settle(ClientKey offered) async => _key ??= offered;
  @override
  Future<DeviceToken?> readToken() async => _token;
  @override
  Future<void> writeToken(DeviceToken token) async => _token = token;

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

/// The credential of this device, as the client uses it.
final class DeviceCredential {
  DeviceCredential._(
    this._store,
    this.key,
    this._token, {
    required this.isKept,
  });

  /// A key with nothing to keep it, for a service that is asked nothing before the socket opens.
  DeviceCredential.ofKey(this.key)
    : _store = null,
      _token = null,
      isKept = false;

  /// Reads it from the store, and gives the store a key when it has none.
  static Future<DeviceCredential> open(CredentialStore store) async {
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
      final key = await store.settle(own);
      if (!isClientKey(key.value)) throw const FormatException('no key');
      return DeviceCredential._(
        store,
        key,
        await store.readToken(),
        isKept: true,
      );
    }

    try {
      return await Future.any([read(), waited.future]);
    } on Object {
      // A device may refuse to keep anything, or have no room left.
      return DeviceCredential._(null, own, null, isKept: false);
    } finally {
      turns.cancel();
    }
  }

  final CredentialStore? _store;

  /// What the client offers on every connection.
  final ClientKey key;

  /// False when the store kept nothing: the key is of this run alone, and gone with it.
  final bool isKept;
  DeviceToken? _token;

  /// What lets the device in. Null in a browser, and before it was paired.
  DeviceToken? get token => _token;

  /// Keeps the token a link gave. Returns whether it is kept.
  Future<bool> keep(DeviceToken token) async {
    final store = _store;
    if (store == null) return false;
    try {
      await store.writeToken(token);
    } on Object {
      return false;
    }
    _token = token;
    return true;
  }

  @override
  String toString() => 'DeviceCredential(…)';
}
