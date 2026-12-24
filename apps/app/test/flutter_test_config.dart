import 'dart:async';

import 'package:flutter_test/flutter_test.dart';

/// Runs before every test file. A tap that lands on something else fails the test: one that only warns lets a test pass
/// that did nothing.
Future<void> testExecutable(FutureOr<void> Function() testMain) async {
  WidgetController.hitTestWarningShouldBeFatal = true;
  await testMain();
}
