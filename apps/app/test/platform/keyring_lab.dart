import 'dart:io';

import 'package:app/platform/safe/safe_place.dart';
import 'package:app/platform/safe/secret_service.dart';
import 'package:flutter_test/flutter_test.dart';

import 'safe_contract.dart';

/// Linux: the safe place against a real keyring. `tool/keyring.sh` runs it, with a keyring of its own that ends with it. By
/// its name no other run of the tests takes it, and outside the lab of that script it refuses to run.
void main() {
  const place = SecretServicePlace();
  const service = 'https://trial-one.example-tailnet.ts.net';
  final isLab = Platform.isLinux && Platform.environment['FOLDBOTS_KEYRING_LAB'] == Platform.environment['HOME'];
  Matcher fails(SafeTrouble trouble) => throwsA(isA<SafeFailure>().having((it) => it.trouble, 'trouble', trouble));

  if (!isLab) {
    test('runs in its lab', () => fail('Run tool/keyring.sh: outside its lab this would ask the keyring of the owner'));
    return;
  }
  switch (const String.fromEnvironment('keyring')) {
    case 'none':
      test('with no keyring there is no safe place, and no silence about it', () async {
        await expectLater(place.read(service), fails(SafeTrouble.noPlace));
        await expectLater(place.write(service, 'text'), fails(SafeTrouble.noPlace));
        await expectLater(place.forget(service), fails(SafeTrouble.noPlace));
      });
    case 'locked':
      test('a locked keyring did not open: it is not taken for an empty one', () async {
        await expectLater(place.read(service), fails(SafeTrouble.shut));
        await expectLater(place.read('https://trial-two.example-tailnet.ts.net'), fails(SafeTrouble.shut));
        await expectLater(place.forget(service), fails(SafeTrouble.shut));
      });
    default:
      for (final MapEntry(key: says, value: run) in safeContract.entries) {
        test(says, () => cleanly(place, run));
      }
      test('keeps a login for the lab that finds the keyring locked', () => place.write(service, 'login'));
  }
}
