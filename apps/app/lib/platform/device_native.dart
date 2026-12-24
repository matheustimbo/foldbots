import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:url_launcher/url_launcher_string.dart';

import '../theme/tokens.g.dart';
import 'device.dart';

/// Reads what was kept at once, before the first frame: one small file costs less than a plugin's round
/// trip to the platform, and the first frame has the owner's theme.
ThisDevice openDevice() {
  final folder = _folder();
  return NativeDevice(folder == null ? null : File('$folder${Platform.pathSeparator}kept.json'));
}

/// The folder the platform gives this app for its own files. Null when it says none.
String? _folder() {
  final env = Platform.environment;
  String? under(String? base, String path) => base == null || base.isEmpty ? null : '$base/$path';
  return switch (Platform.operatingSystem) {
    // The engine points the temporary folder at the app's own `code_cache`, beside its `files`.
    'android' => '${Directory.systemTemp.parent.path}/files',
    // The app's own container, on a phone and in the sandbox of a computer.
    'ios' || 'macos' => under(env['HOME'], 'Library/Application Support/FoldBots'),
    'linux' => under(env['XDG_CONFIG_HOME'], 'foldbots') ?? under(env['HOME'], '.config/foldbots'),
    'windows' => under(env['APPDATA'], 'FoldBots'),
    _ => null,
  };
}

final class NativeDevice implements ThisDevice {
  NativeDevice(this._file) : _kept = _read(_file);

  final File? _file;
  final Map<String, String> _kept;

  static Map<String, String> _read(File? file) {
    try {
      final kept = jsonDecode(file!.readAsStringSync()) as Map<String, Object?>;
      return {
        for (final MapEntry(:key, :value) in kept.entries)
          if (value is String) key: value,
      };
    } on Object {
      return {}; // The first time, or a file someone broke: what the owner chooses next writes it anew.
    }
  }

  @override
  String? read(String key) => _kept[key];

  @override
  void keep(String key, String value) {
    _kept[key] = value;
    _write();
  }

  @override
  void forget(String key) {
    if (_kept.remove(key) != null) _write();
  }

  void _write() {
    final file = _file;
    if (file == null) return;
    try {
      file.parent.createSync(recursive: true);
      // Beside it first: an app closed halfway leaves the old file whole.
      File('${file.path}.new')
        ..writeAsStringSync(jsonEncode(_kept))
        ..renameSync(file.path);
    } on FileSystemException {
      // Kept until the app closes.
    }
  }

  @override
  void onKeptElsewhere(void Function() changed) {}
  @override
  void showTheme(FoldTheme theme) {}
  @override
  void open(String address) => unawaited(launchUrlString(address, mode: LaunchMode.externalApplication));
  @override
  Null get reload => null;
}
