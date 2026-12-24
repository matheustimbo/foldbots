import 'package:flutter/widgets.dart';

import 'app.dart';
import 'platform/device_native.dart' if (dart.library.js_interop) 'platform/device_web.dart';
import 'routes/history_memory.dart' if (dart.library.js_interop) 'routes/history_web.dart';
import 'store/stand_in.dart';

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  runApp(FoldBotsApp(client: StandInClient(), history: deviceHistory(), device: openDevice()));
}
