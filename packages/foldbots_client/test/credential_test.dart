// The port of apps/web/src/core/key.test.ts, and the token an app keeps beside the key.
import 'dart:async';

import 'package:fake_async/fake_async.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:test/test.dart';

final _shape = RegExp(r'^[A-Za-z0-9_-]{22,128}$');
final _older = ClientKey('b' * 64);
final _token = DeviceToken('t' * 43);
final _home = Uri.parse('wss://machine.example-tailnet.ts.net/service');
final _other = Uri.parse('wss://other.example-tailnet.ts.net/service');

/// A store that does what a test says.
final class _Store implements CredentialStore {
  _Store({this._settle, this._read, this._write});
  final Future<ClientKey> Function(ClientKey offered)? _settle;
  final Future<DeviceToken?> Function()? _read;
  final Future<void> Function(DeviceToken token)? _write;

  @override
  Future<ClientKey> settle(String service, ClientKey offered) =>
      _settle?.call(offered) ?? Future.value(offered);
  @override
  Future<DeviceToken?> readToken(String service) =>
      _read?.call() ?? Future.value();
  @override
  Future<void> writeToken(String service, DeviceToken token) =>
      _write?.call(token) ?? Future.value();
}

void main() {
  group("the client's key", () {
    test('is the same each time this device opens the app, and another in '
        'another device', () async {
      final store = MemoryCredentialStore();
      final first = await DeviceCredential.open(store, _home);
      expect(first.key.value, matches(_shape));
      expect(first.isKept, isTrue);
      expect((await DeviceCredential.open(store, _home)).key, first.key);
      final other = await DeviceCredential.open(MemoryCredentialStore(), _home);
      expect(other.key, isNot(first.key));
    });

    test('is one for two that open at once', () async {
      final store = MemoryCredentialStore();
      final [one, two] = await Future.wait([
        DeviceCredential.open(store, _home),
        DeviceCredential.open(store, _home),
      ]);
      expect(two.key, one.key);
    });

    test('serves the app when the device keeps nothing, and says that it does '
        'not', () async {
      for (final store in [
        _Store(settle: (_) => throw StateError('denied')),
        _Store(settle: (_) async => throw StateError('full')),
        _Store(settle: (_) async => const ClientKey('not a key')),
        _Store(read: () async => throw StateError('locked')),
      ]) {
        final credential = await DeviceCredential.open(store, _home);
        expect(credential.key.value, matches(_shape));
        expect(credential.isKept, isFalse);
        expect(credential.token, isNull);
        expect(await credential.keep(_token), isFalse);
        expect(credential.token, isNull);
      }
    });

    test('does not wait for ever for the device', () {
      fakeAsync((time) {
        DeviceCredential? credential;
        unawaited(
          DeviceCredential.open(
            _Store(settle: (_) => Completer<ClientKey>().future),
            _home,
          ).then((c) => credential = c),
        );
        time.elapse(const Duration(milliseconds: keyWaitMs - 1));
        expect(credential, isNull);
        time.elapse(const Duration(milliseconds: 1));
        expect(credential?.isKept, isFalse);
        expect(time.pendingTimers, isEmpty);
      });
    });

    test('does not count against the device the time the app itself stood '
        'still', () {
      fakeAsync((time) {
        final answer = Completer<ClientKey>();
        DeviceCredential? credential;
        unawaited(
          DeviceCredential.open(
            _Store(settle: (_) => answer.future),
            _home,
          ).then((c) => credential = c),
        );
        // However long it stood, it finds its next timer due, and hears it before the store.
        time.elapseBlocking(const Duration(hours: 1));
        time.elapse(Duration.zero);
        answer.complete(_older);
        time.flushMicrotasks();
        expect(credential?.key, _older);
        expect(credential?.isKept, isTrue);
      });
    });
  });

  group("the device's token", () {
    test('is kept by the device before the client holds it', () async {
      final store = MemoryCredentialStore();
      final credential = await DeviceCredential.open(store, _home);
      expect(credential.token, isNull);
      expect(await credential.keep(_token), isTrue);
      expect(credential.token, _token);
      expect((await DeviceCredential.open(store, _home)).token, _token);
    });

    test('is not held when the device does not keep it', () async {
      final credential = await DeviceCredential.open(
        _Store(write: (_) async => throw StateError('full')),
        _home,
      );
      expect(await credential.keep(_token), isFalse);
      expect(credential.token, isNull);
    });

    test('is of the service that gave it: another gets neither it nor the key, '
        'and takes nothing from the first', () async {
      final store = MemoryCredentialStore();
      final home = await DeviceCredential.open(store, _home);
      await home.keep(_token);
      final other = await DeviceCredential.open(store, _other);
      expect(other.token, isNull);
      expect(other.key, isNot(home.key));
      await other.keep(DeviceToken('u' * 43));
      final again = await DeviceCredential.open(store, httpOf(_home));
      expect((again.key, again.token), (home.key, _token));
    });

    test('is in no text of what holds it', () async {
      final store = MemoryCredentialStore();
      final credential = await DeviceCredential.open(store, _home);
      await credential.keep(_token);
      for (final holder in [store, credential]) {
        expect('$holder', isNot(contains(_token.value)));
        expect('$holder', isNot(contains(credential.key.value)));
      }
    });
  });
}
