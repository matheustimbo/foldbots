import 'package:app/app.dart';
import 'package:app/platform/device_native.dart' if (dart.library.js_interop) 'package:app/platform/device_web.dart';
import 'package:app/routes/history_memory.dart' if (dart.library.js_interop) 'package:app/routes/history_web.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart' show FileId;
import 'package:foldbots_client/testing.dart';

import 'controls.dart';
import 'painted.dart';
import 'scenes.dart';

/// The app with made-up bots and no service, to look at and to measure: `flutter run -t test/demo/main.dart`.
/// `--dart-define=scene=many` picks another of `scenes.dart`, and `scene=controls` every shared
/// control on one page. `--dart-define=slow=10` makes every motion ten times as long, to look at it.
/// It is under `test/`, so no build of the app can hold it.
Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  const name = String.fromEnvironment('scene', defaultValue: 'ordinary');
  if (name == 'controls') return runApp(ControlsDemo(device: openDevice()));
  timeDilation = const int.fromEnvironment('slow', defaultValue: 1).toDouble();
  final scene = scenes[name]!;
  final client = FakeClient(scene());
  if (name == 'pictures' || name == 'owner-pictures') {
    for (final MapEntry(key: id, value: (width, height)) in pictureSizes.entries) {
      client.fileBytes[FileId(id)] = await painted(width, height);
    }
  }
  runApp(FoldBotsApp(client: client, history: deviceHistory(), device: openDevice()));
}
