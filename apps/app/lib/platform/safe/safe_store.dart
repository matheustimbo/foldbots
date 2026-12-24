import 'dart:convert';

import 'package:foldbots_client/foldbots_client.dart';

import 'safe_place.dart';

/// The client's [CredentialStore] over the device's safe place, with one text there for each service: the key and the
/// token come and go together.
///
/// What it read stays in memory until the app closes. The app reads it before it makes the client, which would take a
/// place that did not open for a device that keeps nothing.
final class SafeCredentialStore implements CredentialStore {
  SafeCredentialStore(this._place);

  /// How long the app waits for a text. Longer than anybody takes to type the password of a keyring.
  static const patience = Duration(minutes: 1);

  final SafePlace _place;
  final _read = <String, _Login?>{};
  Future<void> _last = Future.value();

  /// Fails when this device has no safe place at all.
  Future<void> check() => _inTurn(() async {
    try {
      await _ask(() => _place.read('https://nothing.invalid').timeout(patience));
    } on SafeFailure catch (failed) {
      if (failed.trouble == SafeTrouble.noPlace) rethrow;
      // It has one, and what is wrong with it is told when it is needed.
    }
  });

  @override
  Future<ClientKey> settle(String service, ClientKey offered) => _inTurn(() async {
    if (await _login(service) case final login?) return login.key;
    final login = _Login(offered, null);
    await _write(service, login);
    return login.key;
  });

  @override
  Future<DeviceToken?> readToken(String service) => _inTurn(() async => (await _login(service))?.token);

  @override
  Future<void> writeToken(String service, DeviceToken token) => _inTurn(() async {
    final login = await _login(service);
    if (login == null) throw StateError('a token with no key to go beside');
    await _write(service, _Login(login.key, token));
  });

  /// Keeps nothing of [service] any more: this device was removed there.
  Future<void> forget(String service) => _inTurn(() async {
    await _ask(() => _place.forget(service));
    _read[service] = null;
  });

  Future<_Login?> _login(String service) async {
    if (_read.containsKey(service)) return _read[service];
    final text = await _ask(() => _place.read(service).timeout(patience));
    return _read[service] = text == null ? null : _Login.of(text);
  }

  Future<void> _write(String service, _Login login) async {
    await _ask(() => _place.write(service, login.text));
    _read[service] = login;
  }

  /// Whatever the place throws, a fault of its own included, is a [SafeFailure] from here on: the app has a page for that
  /// one alone.
  Future<T> _ask<T>(Future<T> Function() run) async {
    try {
      return await run();
    } on SafeFailure {
      rethrow;
    } on Object {
      // Its text could have something of what is kept.
      throw const SafeFailure(SafeTrouble.shut);
    }
  }

  /// One at a time: two that settle at once get one key.
  Future<T> _inTurn<T>(Future<T> Function() run) {
    final mine = _last.then((_) => run());
    _last = mine.then((_) {}, onError: (_) {});
    return mine;
  }

  @override
  String toString() => 'SafeCredentialStore(…)';
}

final class _Login {
  const _Login(this.key, this.token);

  /// A text that is not one of ours is never taken for nothing: that would write over it.
  factory _Login.of(String text) {
    try {
      final read = jsonDecode(text) as Map<String, Object?>;
      final key = read['key'] as String?;
      final token = read['token'] as String?;
      if (isClientKey(key)) return _Login(ClientKey(key!), token == null ? null : DeviceToken(token));
    } on Object {
      // Its text would be in the error.
    }
    throw const SafeFailure(SafeTrouble.shut);
  }

  final ClientKey key;
  final DeviceToken? token;

  String get text => jsonEncode({'key': key.value, 'token': ?token?.value});

  @override
  String toString() => '_Login(…)';
}
