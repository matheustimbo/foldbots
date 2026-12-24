import 'package:flutter_test/flutter_test.dart';

import '../demo/pair_loop.dart';

/// The loop forgets what the last one left. In a release that would be the owner's own login.
void main() {
  test('the loop does not run in a release, and says why', () {
    expect(refusal(isRelease: true), contains('release'));
    expect(refusal(isRelease: false), isNull);
  });
}
