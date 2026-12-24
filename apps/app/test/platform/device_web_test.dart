@TestOn('browser')
library;

import 'dart:js_interop';

import 'package:app/platform/device_web.dart';
import 'package:flutter_test/flutter_test.dart';

/// What only a browser can say of this device. `tool/check.sh` runs it in Chrome.
void main() {
  test('the browser asks before it leaves the page only while something holds it', () {
    // A browser asks when someone who hears this event says no to it.
    bool asks() => !_window.dispatchEvent(_Event('beforeunload', _EventInit(cancelable: true)));
    final device = openDevice();
    expect(asks(), isFalse);
    device
      ..holdLeaving(true)
      ..holdLeaving(true);
    expect(asks(), isTrue);
    device.holdLeaving(false);
    expect(asks(), isFalse);
  });
}

@JS('window')
external _Window get _window;

extension type _Window(JSObject _) implements JSObject {
  external bool dispatchEvent(_Event event);
}

@JS('Event')
extension type _Event._(JSObject _) implements JSObject {
  external factory _Event(String type, _EventInit how);
}

extension type _EventInit._(JSObject _) implements JSObject {
  external factory _EventInit({bool cancelable});
}
