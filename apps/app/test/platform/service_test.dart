import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:app/platform/device.dart';
import 'package:app/platform/service.dart';
import 'package:app/platform/service_native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../app_kit.dart';

/// A device that tells which names it was asked for.
final class _Asked implements ThisDevice {
  _Asked(this._device);
  final TestDevice _device;
  final names = <String>{};

  @override
  String? stored(String key) {
    names.add(key);
    return _device.stored(key);
  }

  @override
  void onKeptElsewhere(void Function() changed) {}

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

const _channel = CommandEnvelope(
  commandId: CommandId('command-00000000000000000001'),
  command: MakeChannel(spaceId: SpaceId('space-1'), name: 'Casa', botIds: [BotId('bento')]),
);

void main() {
  final one = Uri.parse('wss://machine.example-tailnet.ts.net/socket');
  final other = Uri.parse('wss://other.example-tailnet.ts.net/socket');

  Future<Set<String>> namesOf(Uri service, TestDevice device) async {
    final asked = _Asked(device);
    await clientOf(service, asked, MemoryCredentialStore(), name: 'FoldBots');
    return asked.names;
  }

  test('what is kept for one service is under names that no other has', () async {
    final device = TestDevice();
    final ones = await namesOf(one, device);
    expect(ones, hasLength(4));
    expect(ones, everyElement(endsWith('https://machine.example-tailnet.ts.net')));
    expect(ones.intersection(await namesOf(other, device)), isEmpty);
    expect(await namesOf(one, device), ones, reason: 'the next time the app starts');
    expect(await namesOf(Uri.parse('wss://machine.example-tailnet.ts.net:8443/socket'), device), isNot(ones));
  });

  test('a channel that one service did not answer goes to it again, and never to another', () async {
    final device = TestDevice();
    final name = (await namesOf(one, device)).singleWhere((name) => name.contains('newChannel'));
    device.kept[name] = jsonEncode(_channel.toJson());
    expect((await clientOf(one, device, MemoryCredentialStore(), name: 'FoldBots')).state.pending.keys, [
      _channel.commandId,
    ]);
    expect((await clientOf(other, device, MemoryCredentialStore(), name: 'FoldBots')).state.pending, isEmpty);
  });

  test(
    'an app that starts with no link asks whether it is still let in, and forgets what it kept when it is not',
    () async {
      final service = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      addTearDown(() => service.close(force: true));
      final asked = <String>[];
      service.listen((request) async {
        asked.add(request.uri.path);
        await request.drain<void>();
        request.response
          ..statusCode = HttpStatus.unauthorized
          ..write(jsonEncode(const EntryRefused(reason: EntryRefusalKnown.deviceRemoved).toJson()));
        await request.response.close();
      });
      final address = Uri.parse('ws://localhost:${service.port}/socket');
      final device = TestDevice();
      final name = (await namesOf(address, device)).singleWhere((name) => name.contains('newChannel'));
      device.kept[name] = jsonEncode(_channel.toJson());
      final client = await clientOf(address, device, MemoryCredentialStore(), name: 'FoldBots no Mac');
      addTearDown(client.stop);
      final out = Completer<Barred>();
      client
        ..listen(() {
          if (client.state.entry case EntryBarred(:final why) when !out.isCompleted) out.complete(why);
        })
        ..start();
      expect(
        await out.future.timeout(const Duration(seconds: 5)),
        const BarredByService(EntryRefusalKnown.deviceRemoved),
      );
      expect(asked, ['/session'], reason: 'no socket is opened');
      expect(device.kept, isNot(contains(name)));
    },
  );

  test('a page has the names it was given', () async {
    final asked = _Asked(TestDevice());
    await clientOf(one, asked, MemoryCredentialStore(), name: 'Firefox', named: (name) => name);
    expect(asked.names, {'foldbots.removedDevices', 'foldbots.newBot', 'foldbots.newChannel', 'foldbots.seenUpdates'});
  });

  test('each system has a name that the owner knows it by', () {
    expect(
      [
        for (final system in ['ios', 'android', 'macos', 'windows', 'linux', 'fuchsia']) appName(system),
      ],
      [
        for (final system in ['iPhone', 'Android', 'Mac', 'Windows', 'Linux']) 'FoldBots no $system',
        'FoldBots',
      ],
    );
  });
}
