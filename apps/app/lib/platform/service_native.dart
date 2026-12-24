import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../words/words.dart';
import 'device.dart';
import 'service.dart';

/// The client of the service that this device is paired with. Null: nothing says where the service is.
///
/// The page that takes a link, and the safe place for the credential it gives, are still to be made. Until then
/// `--dart-define=FOLDBOTS_SERVICE=<address>` names a service for a try, with a key that lasts until the app closes.
Future<FoldClient?> openClient(ThisDevice device) async {
  final address = serviceAddress(const [String.fromEnvironment('FOLDBOTS_SERVICE')], Uri.parse('https://localhost'));
  return address == null
      ? null
      : clientOf(address, device, MemoryCredentialStore(), name: appName(Platform.operatingSystem));
}

/// What this device calls itself on [system], for the owner to know it by in the list of devices.
@visibleForTesting
String appName(String system) => switch (system) {
  'ios' => t.device.named(t.entry.app, 'iPhone'),
  'android' => t.device.named(t.entry.app, 'Android'),
  'macos' => t.device.named(t.entry.app, 'Mac'),
  'windows' => t.device.named(t.entry.app, 'Windows'),
  'linux' => t.device.named(t.entry.app, 'Linux'),
  _ => t.entry.app,
};
