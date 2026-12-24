import 'dart:async';
import 'dart:io';

import 'package:flutter/widgets.dart';

import '../routes/history_memory.dart';
import '../screens/way_in/native_app.dart';
import 'device_native.dart';
import 'safe/safe_place.dart';
import 'service_native.dart';

Future<void> start() async {
  WidgetsFlutterBinding.ensureInitialized();
  final device = openDevice();
  final way = WayIn(device, thisSafePlace(), name: appName(Platform.operatingSystem));
  runApp(NativeApp(way: way, device: device, history: deviceHistory));
  // The safe place may take a while to answer, and the first frame does not wait for it.
  unawaited(way.start());
}
