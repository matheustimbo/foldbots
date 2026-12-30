import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

const _channel = MethodChannel('foldbots/pictures');

/// The device says no more than what came of it: [reads] is told at once.
Future<List<Uint8List>> choose(int left, List<String> labels, VoidCallback reads) async {
  reads();
  return await _channel.invokeListMethod<Uint8List>('choose', {'left': left, 'labels': labels}) ?? [];
}

/// The pictures, or else the text. Never both: the text of a file that was copied is its name.
Future<void> _paste(void Function(Future<List<Uint8List>> Function()) receive) async {
  final hasPictures = await _channel.invokeMethod<bool>('hasPictures') ?? false;
  if (hasPictures) return receive(() async => await _channel.invokeListMethod<Uint8List>('paste') ?? []);
  final field = FocusManager.instance.primaryFocus?.context;
  if (field != null && field.mounted) {
    Actions.maybeInvoke(field, const PasteTextIntent(SelectionChangedCause.keyboard));
  }
}

VoidCallback listen(void Function(Future<List<Uint8List>> Function()) receive, bool Function() focused) {
  if (defaultTargetPlatform != TargetPlatform.macOS) return () {};
  KeyEventResult key(KeyEvent event) {
    if (event is KeyUpEvent ||
        event.logicalKey != LogicalKeyboardKey.keyV ||
        !HardwareKeyboard.instance.isMetaPressed ||
        !focused()) {
      return KeyEventResult.ignored;
    }
    // Held down, it pastes once: the field would paste the text of what is a picture.
    if (event is KeyDownEvent) unawaited(_paste(receive));
    return KeyEventResult.handled;
  }

  // Before the field, which would paste the text.
  FocusManager.instance.addEarlyKeyEventHandler(key);
  return () => FocusManager.instance.removeEarlyKeyEventHandler(key);
}
