import 'dart:convert';

import 'package:app/platform/safe/safe_place.dart';
import 'package:app/platform/safe/safe_store.dart';
import 'package:app/platform/safe/secret_service.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';

import 'memory_place.dart';
import 'safe_contract.dart';

const _service = 'https://machine.example-tailnet.ts.net';
const _channel = MethodChannel('dev.foldbots.app/safe');
final _token = DeviceToken('t' * 43);

Matcher _fails(SafeTrouble trouble) => throwsA(isA<SafeFailure>().having((it) => it.trouble, 'trouble', trouble));

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  group('a safe place', () {
    for (final MapEntry(key: says, value: run) in safeContract.entries) {
      test(says, () => cleanly(MemoryPlace(), run));
    }
  });

  group('a place that does not open', () {
    test('is not taken for one with nothing in it, and is written nothing', () async {
      final place = MemoryPlace()
        ..texts[_service] = 'kept'
        ..readFails = SafeTrouble.shut;
      final store = SafeCredentialStore(place);
      await expectLater(store.settle(_service, drawnKey()), _fails(SafeTrouble.shut));
      await expectLater(store.readToken(_service), _fails(SafeTrouble.shut));
      await expectLater(store.writeToken(_service, _token), _fails(SafeTrouble.shut));
      expect(place.asked, everyElement('read'));
      expect(place.texts, {_service: 'kept'});
    });

    test('opens the next time it is asked', () async {
      final place = MemoryPlace();
      final key = await SafeCredentialStore(place).settle(_service, drawnKey());
      place.readFails = SafeTrouble.shut;
      final store = SafeCredentialStore(place);
      await expectLater(store.settle(_service, drawnKey()), _fails(SafeTrouble.shut));
      place.readFails = null;
      expect(await store.settle(_service, drawnKey()), key);
    });
  });

  test('a login is kept once the place said so, and neither a key nor one in memory alone is', () async {
    final place = MemoryPlace();
    final store = SafeCredentialStore(place, patience: const Duration(milliseconds: 20));
    expect(store.keepsLogin(_service), isFalse);
    await store.settle(_service, drawnKey());
    expect(store.keepsLogin(_service), isFalse);
    place.hangs.add('write');
    await store.writeToken(_service, _token);
    expect(await store.readToken(_service), _token);
    expect(store.keepsLogin(_service), isFalse);
    place.hangs.clear();
    await store.writeToken(_service, _token);
    expect(store.keepsLogin(_service), isTrue);
    await store.forget(_service);
    expect(store.keepsLogin(_service), isFalse);
  });

  test('a text that is not ours is left as it is, and is not in what the failure says', () async {
    for (final text in ['', 'secret', '[]', '{}', '{"key":"secret"}', '{"key":7}', '{"key":"${'k' * 64}","token":7}']) {
      final place = MemoryPlace()..texts[_service] = text;
      final store = SafeCredentialStore(place);
      Object? failure;
      try {
        await store.settle(_service, drawnKey());
      } on Object catch (error) {
        failure = error;
      }
      expect(failure, isA<SafeFailure>(), reason: text);
      expect('$failure', isNot(contains('secret')));
      expect(place.texts, {_service: text});
    }
  });

  test('a token that was not written is not held', () async {
    final place = MemoryPlace();
    final store = SafeCredentialStore(place);
    await store.settle(_service, drawnKey());
    place.writeFails = SafeTrouble.shut;
    await expectLater(store.writeToken(_service, _token), _fails(SafeTrouble.shut));
    expect(await store.readToken(_service), isNull);
  });

  group('a place that never answers', () {
    late MemoryPlace place;
    late SafeCredentialStore store;
    setUp(() {
      place = MemoryPlace();
      store = SafeCredentialStore(place, patience: const Duration(milliseconds: 30));
    });

    test('is one that did not open, and what comes after is not behind it', () async {
      for (final (what, ask) in [
        ('read', () => store.readToken(_service)),
        ('write', () => store.settle(_service, drawnKey())),
        ('forget', () => store.forget(_service)),
      ]) {
        place.hangs.add(what);
        await expectLater(ask(), _fails(SafeTrouble.shut), reason: what);
        place.hangs.clear();
      }
      final key = await store.settle(_service, drawnKey());
      expect(place.texts[_service], contains(key.value));
    });

    test('is read again after a write of which nobody knows the end', () async {
      place.hangs.add('write');
      await expectLater(store.settle(_service, drawnKey()), _fails(SafeTrouble.shut));
      place.hangs.clear();
      final late = drawnKey();
      place.texts[_service] = jsonEncode({'key': late.value}); // It got there after all.
      expect(await store.settle(_service, drawnKey()), late);
    });

    test('leaves the token of a spent link in memory, and says so', () async {
      await store.settle(_service, drawnKey());
      expect(store.isKept(_service), isTrue);
      place.hangs.add('write');
      await store.writeToken(_service, _token);
      expect(store.isKept(_service), isFalse);
      expect(await store.readToken(_service), _token);
      expect(place.texts[_service], isNot(contains(_token.value)));
      place.hangs.clear();
      await store.writeToken(_service, _token);
      expect(store.isKept(_service), isTrue);
      expect(place.texts[_service], contains(_token.value));
    });
  });

  test('neither the key nor the token is in the text of what holds them', () async {
    final store = SafeCredentialStore(MemoryPlace());
    final key = await store.settle(_service, drawnKey());
    await store.writeToken(_service, _token);
    expect('$store', isNot(anyOf(contains(key.value), contains(_token.value))));
  });

  group('the system', () {
    void answers(Future<Object?> Function(MethodCall call) answer) =>
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(_channel, answer);
    tearDown(
      () => TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(_channel, null),
    );

    test('is told the service, and that this build is a trial', () async {
      final calls = <MethodCall>[];
      answers((call) async {
        calls.add(call);
        return null;
      });
      await const ChannelPlace().write(_service, 'text');
      expect(calls.single.method, 'write');
      expect(calls.single.arguments, {'service': _service, 'trial': true, 'text': 'text'});
    });

    test('says that it has no place, or that it did not open, and nothing else of why', () async {
      for (final (code, trouble) in [('noPlace', SafeTrouble.noPlace), ('shut', SafeTrouble.shut)]) {
        answers((_) async => throw PlatformException(code: code, message: 'secret', details: -34018));
        await expectLater(
          const ChannelPlace().read(_service),
          throwsA(isA<SafeFailure>().having((it) => '$it', 'text', 'SafeFailure(${trouble.name}, -34018)')),
        );
      }
    });

    test('has no place when nobody answers for it', () async {
      await expectLater(const ChannelPlace().read(_service), _fails(SafeTrouble.noPlace));
    });

    test('has no place on Windows, and none on Linux with no libsecret', () async {
      for (final place in [safePlaceOf('windows'), const SecretServicePlace(library: 'libnothing-of-the-kind.so.0')]) {
        await expectLater(place.read(_service), _fails(SafeTrouble.noPlace));
        await expectLater(place.write(_service, jsonEncode({})), _fails(SafeTrouble.noPlace));
        await expectLater(place.forget(_service), _fails(SafeTrouble.noPlace));
      }
    });
  });
}
