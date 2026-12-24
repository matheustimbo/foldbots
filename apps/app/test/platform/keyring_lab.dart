import 'package:app/platform/safe/safe_place.dart';
import 'package:app/platform/safe/secret_service.dart';
import 'package:flutter_test/flutter_test.dart';

import 'safe_contract.dart';

/// Linux: the contract of the safe place against a real keyring. `tool/keyring.sh` runs it, with a keyring of its own that
/// ends with it. By its name no other run of the tests takes it.
void main() {
  const place = SecretServicePlace();
  const isBare = bool.fromEnvironment('bare');
  if (isBare) {
    test('with no keyring there is no safe place, and no silence about it', () async {
      final none = throwsA(isA<SafeFailure>().having((it) => it.trouble, 'trouble', SafeTrouble.noPlace));
      await expectLater(place.read('https://trial-one.example-tailnet.ts.net'), none);
      await expectLater(place.write('https://trial-one.example-tailnet.ts.net', 'text'), none);
      await expectLater(place.forget('https://trial-one.example-tailnet.ts.net'), none);
    });
    return;
  }
  for (final MapEntry(key: says, value: run) in safeContract.entries) {
    test(says, () => cleanly(place, run));
  }
}
