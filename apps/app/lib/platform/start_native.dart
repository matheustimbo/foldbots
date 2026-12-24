import 'dart:async';
import 'dart:io';

import 'package:flutter/widgets.dart';

import '../routes/history_memory.dart';
import '../screens/way_in/native_app.dart';
import 'device.dart';
import 'device_native.dart';
import 'safe/safe_place.dart';
import 'service_native.dart';

/// A test gives it its own [device] and [place].
Future<void> start({ThisDevice? device, SafePlace? place}) async {
  WidgetsFlutterBinding.ensureInitialized();
  device ??= openDevice();
  final way = WayIn(device, place ?? thisSafePlace(), name: appName(Platform.operatingSystem));
  runApp(NativeApp(way: way, device: device, history: deviceHistory));
  // The safe place may take a while to answer, and the first frame does not wait for it.
  unawaited(way.start());
}
