import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:url_launcher/url_launcher_string.dart';

import '../theme/tokens.g.dart';
import 'device.dart';
import 'kept_file.dart';
import 'safe/safe_place.dart';

/// Reads what was kept at once, before the first frame: one small file costs less than a plugin's round
/// trip to the platform, and the first frame has the owner's theme.
ThisDevice openDevice() {
  final folder = thisFolder();
  return NativeDevice(folder == null ? null : File('$folder${Platform.pathSeparator}kept.json'));
}

@visibleForTesting
String? thisFolder() => folderOf(
  Platform.operatingSystem,
  env: Platform.environment,
  container: Directory.systemTemp.parent.path,
  trial: isTrial,
);

/// The folder that [system] gives this app for its own files. Null when it says none. [container] is what the temporary
/// folder is in: on a phone, the app's own. A [trial] has one of its own, as it has in the safe place: it never reads,
/// changes or forgets what the app of the owner keeps, which may be on the same computer.
@visibleForTesting
String? folderOf(String system, {required Map<String, String> env, required String container, required bool trial}) {
  String? under(String? base, String path) => base == null || base.isEmpty ? null : '$base/$path';
  final name = trial ? 'FoldBots trial' : 'FoldBots';
  final small = trial ? 'foldbots-trial' : 'foldbots';
  return switch (system) {
    // The engine points the temporary folder at the app's own `code_cache`, beside its `files`.
    'android' => trial ? '$container/files/trial' : '$container/files',
    // Dart gives an app there no environment, so no `HOME`.
    'ios' => '$container/Library/Application Support/$name',
    // The app's own container too, in the sandbox.
    'macos' => under(env['HOME'], 'Library/Application Support/$name'),
    'linux' => under(env['XDG_CONFIG_HOME'], small) ?? under(env['HOME'], '.config/$small'),
    'windows' => under(env['APPDATA'], name),
    _ => null,
  };
}

final class NativeDevice implements ThisDevice {
  NativeDevice(File? file) : _kept = KeptFile(file);

  final KeptFile _kept;

  @override
  String? read(String key) => _kept.read(key);

  /// No page is loaded again here, and another copy of the app may be open.
  @override
  String? stored(String key) => _kept.stored(key);
  @override
  void keep(String key, String value) => _kept.change(key, value);
  @override
  void forget(String key, {String? ifIs}) => _kept.change(key, null, ifIs: ifIs);
  @override
  void note(String key, String value) {}
  @override
  String? takeNote(String key) => null;
  @override
  Future<void> get written => _kept.written;
  @override
  void holdLeaving(bool holds) {}
  @override
  void onKeptElsewhere(void Function() changed) {}
  @override
  void showTheme(FoldTheme theme) {}
  @override
  void open(String address) => unawaited(launchUrlString(address, mode: LaunchMode.externalApplication));

  /// By now both apps come from TestFlight alone. One from the App Store needs another address. A trial comes from no store.
  static const _testFlight = 'itms-beta://';
  @override
  Future<bool> Function()? get openStore => !isTrial && (Platform.isIOS || Platform.isMacOS) ? _openTestFlight : null;

  Future<bool> _openTestFlight() async {
    try {
      return await launchUrlString(_testFlight, mode: LaunchMode.externalApplication);
    } on PlatformException {
      return false;
    }
  }

  @override
  Null get reload => null;
}
