@TestOn('browser')
library;

import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:typed_data';

import 'package:app/platform/device_web.dart';
import 'package:app/platform/pictures_web.dart';
import 'package:app/platform/service.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
// The app's own client is driven here, not the one that keeps nothing.
// ignore: implementation_imports
import 'package:foldbots_client/src/client.dart' show DrivenClient;
import 'package:web/web.dart' as web;

import '../screens/update_kit.dart';

/// What only a browser can say of this device. `tool/check.sh` runs it in Chrome.
void main() {
  test('the browser removes an EXIF GPS directory before upload', () async {
    final canvas = web.HTMLCanvasElement()
      ..width = 8
      ..height = 8;
    final jpeg = base64Decode(canvas.toDataURL('image/jpeg').split(',').last);
    // Little-endian TIFF with a GPS IFD pointer and a north latitude reference.
    final exif = [
      ...ascii.encode('Exif'),
      0,
      0,
      73,
      73,
      42,
      0,
      8,
      0,
      0,
      0,
      1,
      0,
      37,
      136,
      4,
      0,
      1,
      0,
      0,
      0,
      26,
      0,
      0,
      0,
      0,
      0,
      0,
      0,
      1,
      0,
      1,
      0,
      2,
      0,
      2,
      0,
      0,
      0,
      78,
      0,
      0,
      0,
      0,
      0,
      0,
      0,
    ];
    final photo = Uint8List.fromList([255, 216, 255, 225, 0, exif.length + 2, ...exif, ...jpeg.skip(2)]);
    final file = web.File([photo.toJS].toJS, 'location.jpg', web.FilePropertyBag(type: 'image/jpeg'));
    final prepared = await preparePicture(file);
    expect(prepared.take(2), [255, 216]);
    expect(latin1.decode(prepared), isNot(contains('Exif')));
    final svg = web.File(['<svg/>'.toJS].toJS, 'not-a-photo.jpg', web.FilePropertyBag(type: 'image/jpeg'));
    await expectLater(preparePicture(svg), throwsFormatException);
  });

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

  group('the page of another version', () {
    final newer = updates['done']!().copyWith(first: versionNow, hasArrived: false);

    /// The app's own client on the browser's own device, as the page starts.
    Future<FoldClient> starts() async {
      final client = await clientOf(
        Uri.parse('wss://machine.example-tailnet.ts.net/socket'),
        openDevice(),
        MemoryCredentialStore(),
        name: 'FoldBots',
      );
      addTearDown(client.stop);
      return client;
    }

    /// And with another version running.
    Future<FoldClient> opened() async => (await starts())..adopt(updating(newer), _Deaf());

    void fillsInBot(FoldClient client) => client
      ..openDraft()
      ..changeDraft((draft, _) => draft.copyWith(name: 'Ada'));
    void asksForChannel(FoldClient client) => client
      ..openChannel(null)
      ..changeChannel((draft) => draft.copyWith(name: 'Casa', botIds: [for (final bot in client.state.bots) bot.botId]))
      ..saveChannel()
      ..leaveChannel(null);

    setUp(() => _local.clear());
    tearDown(() => _local.clear());

    test('comes at once over a bot that the browser stored, for it is there after', () async {
      final client = await opened();
      expect(client.mayLoadAgain(), LoadAgain.ready);
      fillsInBot(client);
      expect((client.losesOnClosing, client.mayLoadAgain()), (false, LoadAgain.ready));
      expect((await starts()).state.draft?.name, 'Ada');
      asksForChannel(client);
      expect((client.losesOnClosing, client.mayLoadAgain()), (false, LoadAgain.awaitsAnswer));
    });

    for (final (what, does) in [('a bot filled in', fillsInBot), ('a channel asked for', asksForChannel)]) {
      test('waits for $what that the browser does not store', () async {
        _refuseToStore();
        final client = await opened();
        does(client);
        expect((client.losesOnClosing, client.mayLoadAgain()), (true, LoadAgain.losesUnsent));
      });
    }

    test('waits for what the owner changed since the browser stored it', () async {
      final client = await opened();
      fillsInBot(client);
      _refuseToStore();
      client.changeDraft((draft, _) => draft.copyWith(name: 'Ada Lima'));
      expect(client.mayLoadAgain(), LoadAgain.losesUnsent);
    });
  });

  test('what the browser does not store lasts for the visit', () {
    _refuseToStore();
    final device = openDevice()..keep('foldbots.theme', 'light');
    expect(device.read('foldbots.theme'), 'light');
  });
}

/// The storage is full, or the browser is set to keep nothing.
void _refuseToStore() {
  final all = globalContext['Storage']! as JSObject;
  final storage = all['prototype']! as JSObject;
  final stores = storage['setItem'];
  storage['setItem'] = _full.toJS;
  addTearDown(() => storage['setItem'] = stores);
}

void _full(JSAny? key, JSAny? value) => throw StateError('full');

final class _Deaf implements Connection {
  @override
  void send(String text) {}
  @override
  void close() {}
}

@JS('localStorage')
external _Local get _local;

extension type _Local(JSObject _) implements JSObject {
  external void clear();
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
