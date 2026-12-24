import 'package:app/platform/safe/safe_place.dart';
import 'package:app/platform/safe/safe_store.dart';
import 'package:foldbots_client/foldbots_client.dart';

/// What every safe place does, and the store over it. The tests ask it of the one in memory. `test/demo/safe_check.dart`
/// asks it of the real one on a phone or a Mac, and `test/platform/keyring_lab.dart` on Linux: so it needs nothing of the
/// test library.
const _one = 'https://trial-one.example-tailnet.ts.net';
const _two = 'https://trial-one.example-tailnet.ts.net:8443';

final _token = DeviceToken('t' * 43);
final _another = DeviceToken('u' * 43);

void _same(Object? found, Object? wanted, String what) {
  // Nothing of what was found: on a device it could be a real one.
  if (found != wanted) throw StateError('not so: $what');
}

typedef SafeCase = Future<void> Function(SafePlace place);

final Map<String, SafeCase> safeContract = {
  'has nothing at first, and says so with no failure': (place) async {
    _same(await place.read(_one), null, 'nothing is there');
  },
  'gives back what it was given, letter for letter': (place) async {
    const text = '{"a":"ação — 1","b":"\\n"}';
    await place.write(_one, text);
    _same(await place.read(_one), text, 'the text is the same');
  },
  'keeps the last of two': (place) async {
    await place.write(_one, 'first, and the longer one');
    await place.write(_one, 'second');
    _same(await place.read(_one), 'second', 'the last is there');
  },
  'keeps two services apart, on one computer too': (place) async {
    await place.write(_one, 'one');
    _same(await place.read(_two), null, 'the other has nothing');
    await place.write(_two, 'two');
    _same(await place.read(_one), 'one', 'the first is as it was');
    await place.forget(_one);
    _same(await place.read(_one), null, 'the first is gone');
    _same(await place.read(_two), 'two', 'the other is there');
  },
  'forgets, and forgets again': (place) async {
    await place.write(_one, 'one');
    await place.forget(_one);
    await place.forget(_one);
    _same(await place.read(_one), null, 'it is gone');
  },
  'has the credential for the next start of the app': (place) async {
    final credential = await DeviceCredential.open(SafeCredentialStore(place), Uri.parse(_one));
    _same(credential.isKept, true, 'the key is kept');
    _same(await credential.keep(_token), true, 'the token is kept');
    final next = await DeviceCredential.open(SafeCredentialStore(place), Uri.parse(_one));
    _same(next.key, credential.key, 'the key is the same');
    _same(next.token, _token, 'the token is the same');
    final other = await DeviceCredential.open(SafeCredentialStore(place), Uri.parse(_two));
    _same(other.key == credential.key, false, 'another service gets another key');
    _same(other.token, null, 'another service gets no token');
  },
  'gives one key to two that settle at once': (place) async {
    final store = SafeCredentialStore(place);
    final keys = await Future.wait([store.settle(_one, drawnKey()), store.settle(_one, drawnKey())]);
    _same(keys.first, keys.last, 'one key');
    _same((await SafeCredentialStore(place).settle(_one, drawnKey())), keys.first, 'the key that is kept');
  },
  'puts a new token in the place of the one before, beside the same key': (place) async {
    final store = SafeCredentialStore(place);
    final key = await store.settle(_one, drawnKey());
    await store.writeToken(_one, _token);
    await store.writeToken(_one, _another);
    final next = SafeCredentialStore(place);
    _same(await next.readToken(_one), _another, 'the last token');
    _same(await next.settle(_one, drawnKey()), key, 'the same key');
  },
  'has nothing left of a service that the store forgets': (place) async {
    final store = SafeCredentialStore(place);
    await store.settle(_one, drawnKey());
    await store.writeToken(_one, _token);
    await store.forget(_one);
    _same(await store.readToken(_one), null, 'nothing in memory');
    _same(await place.read(_one), null, 'nothing in the place');
  },
};

/// Runs [run] with nothing there before it, and leaves nothing.
Future<void> cleanly(SafePlace place, SafeCase run) async {
  Future<void> clean() async {
    for (final service in [_one, _two]) {
      await place.forget(service);
    }
  }

  await clean();
  try {
    await run(place);
  } finally {
    await clean();
  }
}
