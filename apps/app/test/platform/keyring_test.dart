import 'package:app/platform/safe/safe_place.dart';
import 'package:app/platform/safe/secret_service.dart';
import 'package:flutter_test/flutter_test.dart';

const _service = 'https://machine.example-tailnet.ts.net';

/// A keyring in memory. Some list what they hold while they are locked, and some say that there is nothing.
final class _FakeKeyring implements KeyringCalls {
  _FakeKeyring({this.isLocked = false, this.hidesLocked = false, this.ownerOpens = true});
  final texts = <String, String>{};
  bool isLocked;
  final bool hidesLocked;

  /// The owner gives the password when they are asked.
  final bool ownerOpens;
  int asked = 0;

  @override
  bool finds(String service) => !(isLocked && hidesLocked) && texts.containsKey(service);
  @override
  bool get isDefaultLocked => isLocked;
  @override
  bool unlockDefault() {
    asked++;
    if (ownerOpens) isLocked = false;
    return !isLocked;
  }

  @override
  String? lookup(String service) => isLocked && !unlockDefault() ? null : texts[service];
  @override
  bool store(String service, String text) {
    if (isLocked && !unlockDefault()) return false;
    texts[service] = text;
    return true;
  }

  @override
  bool clear(String service) {
    if (isLocked && !unlockDefault()) return false;
    texts.remove(service);
    return true;
  }
}

final _shut = throwsA(isA<SafeFailure>().having((it) => it.trouble, 'trouble', SafeTrouble.shut));

void main() {
  test('an open keyring says what it has, and what it has not, and asks the owner nothing', () {
    final calls = _FakeKeyring();
    final keyring = Keyring(calls);
    expect(keyring.read(_service), isNull);
    keyring.forget(_service);
    keyring.write(_service, 'login');
    expect(keyring.read(_service), 'login');
    keyring.forget(_service);
    expect(calls.texts, isEmpty);
    expect(calls.asked, 0);
  });

  for (final hides in [true, false]) {
    group('a locked keyring that ${hides ? 'hides' : 'lists'} what it has', () {
      test('is not taken for an empty one when the owner does not open it', () {
        final calls = _FakeKeyring(isLocked: true, hidesLocked: hides, ownerOpens: false)..texts[_service] = 'login';
        final keyring = Keyring(calls);
        expect(() => keyring.read(_service), _shut);
        expect(() => keyring.forget(_service), _shut);
        expect(() => keyring.write(_service, 'another'), _shut);
        expect(calls.texts, {_service: 'login'});
      });

      test('gives it once the owner opened it, and forgets it then', () {
        for (final forgets in [false, true]) {
          final calls = _FakeKeyring(isLocked: true, hidesLocked: hides)..texts[_service] = 'login';
          final keyring = Keyring(calls);
          forgets ? keyring.forget(_service) : expect(keyring.read(_service), 'login');
          expect(calls.texts, forgets ? isEmpty : isNotEmpty);
          expect(calls.asked, 1);
        }
      });
    });
  }

  test('a locked keyring that has nothing says so once the owner opened it, and not before', () {
    expect(Keyring(_FakeKeyring(isLocked: true)).read(_service), isNull);
    expect(() => Keyring(_FakeKeyring(isLocked: true, ownerOpens: false)).read(_service), _shut);
  });
}
