import 'package:flutter/widgets.dart';

import '../app.dart';
import '../routes/history_web.dart';
import '../words/words.dart';
import 'device_web.dart';
import 'service_web.dart';

Future<void> start() async {
  final device = openDevice();
  // First of all, as it takes the code of a link out of the address.
  final opening = openClient(device);
  WidgetsFlutterBinding.ensureInitialized();
  runApp(Splash(t.app.connecting, device: device));
  final client = await opening;
  if (client == null) return runApp(Splash(t.app.noAddress, device: device));
  client.start();
  runApp(FoldBotsApp(client: client, history: deviceHistory(), device: device));
}
