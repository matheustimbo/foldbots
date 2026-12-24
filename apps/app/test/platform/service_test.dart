import 'dart:convert';

import 'package:app/platform/device.dart';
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
  String? read(String key) {
    names.add(key);
    return _device.read(key);
  }

  @override
  void onKeptElsewhere(void Function() changed) {}

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

void main() {
  final one = Uri.parse('wss://machine.example-tailnet.ts.net/socket');
  final other = Uri.parse('wss://other.example-tailnet.ts.net/socket');

  Future<Set<String>> namesOf(Uri service, TestDevice device) async {
    final asked = _Asked(device);
    await clientOf(service, asked, MemoryCredentialStore());
    return asked.names;
  }

  test('what is kept for one service is under names that no other has', () async {
    final device = TestDevice();
    final ones = await namesOf(one, device);
    expect(ones, hasLength(3));
    expect(ones, everyElement(endsWith('https://machine.example-tailnet.ts.net')));
    expect(ones.intersection(await namesOf(other, device)), isEmpty);
    expect(await namesOf(one, device), ones, reason: 'the next time the app starts');
    expect(await namesOf(Uri.parse('wss://machine.example-tailnet.ts.net:8443/socket'), device), isNot(ones));
  });

  test('a channel that one service did not answer goes to it again, and never to another', () async {
    final device = TestDevice();
    const asked = CommandEnvelope(
      commandId: CommandId('command-00000000000000000001'),
      command: MakeChannel(spaceId: SpaceId('space-1'), name: 'Casa', botIds: [BotId('bento')]),
    );
    final name = (await namesOf(one, device)).singleWhere((name) => name.contains('newChannel'));
    device.kept[name] = jsonEncode(asked.toJson());
    expect((await clientOf(one, device, MemoryCredentialStore())).state.pending.keys, [asked.commandId]);
    expect((await clientOf(other, device, MemoryCredentialStore())).state.pending, isEmpty);
  });
}
