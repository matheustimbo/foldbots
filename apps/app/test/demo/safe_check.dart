import 'dart:io';

import 'package:app/platform/safe/safe_place.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

import '../platform/safe_contract.dart';

/// Asks the contract of the safe place of the device it runs on, and prints a line that starts with `SAFE` for each case:
/// `flutter run -t test/demo/safe_check.dart`. A release build of the Mac that no team signed is to say `noPlace` to all.
/// What it keeps is under the names of a trial, of services that are nobody's, and it leaves nothing.
Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  runApp(const SizedBox());
  final place = thisSafePlace();
  var failed = 0;
  for (final MapEntry(key: says, value: run) in safeContract.entries) {
    final took = Stopwatch()..start();
    try {
      await cleanly(place, run);
      debugPrintSynchronously('SAFE ok ${took.elapsedMilliseconds} ms: $says');
    } on Object catch (error) {
      failed++;
      debugPrintSynchronously('SAFE FAIL $error: $says');
    }
  }
  // What the first read of a start costs, beside the first frame.
  final took = Stopwatch()..start();
  try {
    await place.read('https://trial-one.example-tailnet.ts.net');
  } on SafeFailure {
    // Said above.
  }
  debugPrintSynchronously(
    'SAFE done on ${Platform.operatingSystem}, $failed failed, a read ${took.elapsedMicroseconds} us',
  );
}
