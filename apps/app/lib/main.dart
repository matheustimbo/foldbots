import 'package:flutter/widgets.dart';

import 'app.dart';
import 'platform/device_native.dart' if (dart.library.js_interop) 'platform/device_web.dart';
import 'platform/service_native.dart' if (dart.library.js_interop) 'platform/service_web.dart';
import 'routes/history_memory.dart' if (dart.library.js_interop) 'routes/history_web.dart';
import 'words/words.dart';

Future<void> main() async {
  final device = openDevice();
  // First of all on the web, where it takes the code of a link out of the address.
  final opening = openClient(device);
  WidgetsFlutterBinding.ensureInitialized();
  runApp(Splash(t.app.connecting, device: device));
  final client = await opening;
  if (client == null) return runApp(Splash(t.app.noAddress, device: device));
  client.start();
  runApp(FoldBotsApp(client: client, history: deviceHistory(), device: device));
}
