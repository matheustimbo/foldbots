import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

const _channel = MethodChannel('foldbots/pictures');

/// The device says no more than what came of it: [reads] is told at once.
Future<List<Uint8List>> choose(int left, List<String> labels, VoidCallback reads) async {
  reads();
  return await _channel.invokeListMethod<Uint8List>('choose', {'left': left, 'labels': labels}) ?? [];
}

VoidCallback listen(void Function(Future<List<Uint8List>> Function()) receive, bool Function() focused) {
  if (defaultTargetPlatform != TargetPlatform.macOS) return () {};
  bool key(KeyEvent event) {
    if (event is KeyDownEvent &&
        event.logicalKey == LogicalKeyboardKey.keyV &&
        HardwareKeyboard.instance.isMetaPressed &&
        focused()) {
      receive(() async => await _channel.invokeListMethod<Uint8List>('paste') ?? []);
    }
    // Ordinary text pastes still go to Flutter.
    return false;
  }

  HardwareKeyboard.instance.addHandler(key);
  return () => HardwareKeyboard.instance.removeHandler(key);
}
