import 'dart:async';
import 'dart:ui';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/testing.dart';

import 'app_kit.dart';

void main() {
  testWidgets('the app closes once what it kept is on the device', (tester) async {
    final device = TestDevice();
    final writing = Completer<void>();
    device.written = writing.future;
    await showApp(tester, client: FakeClient(), device: device);
    AppExitResponse? answer;
    unawaited(WidgetsBinding.instance.handleRequestAppExit().then((it) => answer = it));
    await tester.pump(const Duration(milliseconds: 100));
    expect(answer, isNull);
    writing.complete();
    await tester.pump();
    expect(answer, AppExitResponse.exit);
  });
}
