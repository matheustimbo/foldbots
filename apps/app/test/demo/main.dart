import 'package:app/app.dart';
import 'package:app/platform/device_native.dart' if (dart.library.js_interop) 'package:app/platform/device_web.dart';
import 'package:app/routes/history_memory.dart' if (dart.library.js_interop) 'package:app/routes/history_web.dart';
import 'package:app/store/stand_in.dart';
import 'package:flutter/widgets.dart';

import 'scenes.dart';

/// The app with made-up bots and no service, to look at and to measure: `flutter run -t test/demo/main.dart`.
/// `--dart-define=scene=many` picks another of `scenes.dart`. It is under `test/`, so no build of the app
/// can hold it.
void main() {
  WidgetsFlutterBinding.ensureInitialized();
  final scene = scenes[const String.fromEnvironment('scene', defaultValue: 'ordinary')]!;
  runApp(FoldBotsApp(client: StandInClient(scene()), history: deviceHistory(), device: openDevice()));
}
