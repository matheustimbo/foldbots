import 'dart:io';

import 'package:app/platform/safe/safe_place.dart';
import 'package:app/platform/safe/safe_store.dart';
import 'package:app/platform/service_native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../app_kit.dart';
import '../pair_service.dart';
import 'memory_place.dart';

/// An app that is opened again and again on one device, against a service behind a real port.
void main() {
  late PairService service;
  late TestDevice device;
  late MemoryPlace place;
  setUp(() async {
    service = await PairService.open();
    device = TestDevice();
    place = MemoryPlace();
  });
  tearDown(() => service.close());

  final open = <WayIn>{};
  WayIn made({Duration patience = SafeCredentialStore.patienceOfOwner}) {
    final way = WayIn(device, place, name: 'FoldBots no Mac', patience: patience);
    open.add(way);
    return way;
  }

  /// The app closes.
  void close(WayIn way) {
    if (open.remove(way)) way.dispose();
  }

  tearDown(() => open.toList().forEach(close));

  Future<void> until(bool Function() isSo) async {
    final waited = Stopwatch()..start();
    while (!isSo()) {
      if (waited.elapsed > const Duration(seconds: 10)) fail('it never came');
      await Future<void>.delayed(const Duration(milliseconds: 5));
    }
  }

  FoldClient clientOn(WayIn way) => (way.now as WayOpen).client;

  /// Pairs by a link, and closes the app.
  Future<void> pair() async {
    final way = made();
    await way.start();
    await way.use(readPairingLink(service.link())!);
    await until(() => clientOn(way).state.entry is EntryNaming);
    clientOn(way).enter('Mac da Lia');
    await until(() => clientOn(way).state.space != null);
    close(way);
  }

  test('a new device asks for a link, and asks nobody anything', () async {
    final way = made();
    await way.start();
    expect(way.now, isA<WayAsking>().having((it) => it.keeps, 'keeps', isTrue));
    expect(place.texts, isEmpty);
    expect(service.asked, isEmpty);
  });

  test('a link pairs only once the owner named the device, and the next start is in without one', () async {
    final way = made();
    await way.start();
    await way.use(readPairingLink(service.link())!);
    await until(() => clientOn(way).state.entry is EntryNaming);
    expect(service.asked, isNot(contains('/pair')));
    expect(device.kept, isNot(contains(WayIn.serviceKey)));
    clientOn(way).enter('Mac da Lia');
    await until(() => clientOn(way).state.space != null);
    close(way);

    service.asked.clear();
    final next = made();
    await next.start();
    await until(() => clientOn(next).state.space != null);
    expect(service.asked, isNot(contains('/pair')));
    expect(service.door.devices, 1);
  });

  test('what lets the device in is in the safe place, and nowhere else', () async {
    await pair();
    final secret = place.texts[service.origin]!;
    final parts = RegExp('[A-Za-z0-9_-]{20,}').allMatches(secret).map((it) => it[0]!).toList();
    expect(parts, hasLength(2));
    for (final MapEntry(:key, :value) in device.kept.entries) {
      for (final part in parts) {
        expect('$key $value', isNot(contains(part)));
      }
    }
  });

  test('a removed device learns it at its next start, says so, and has nothing left', () async {
    await pair();
    service.remove();
    final way = made();
    await way.start();
    await until(() => clientOn(way).state.entry is EntryBarred);
    expect((clientOn(way).state.entry! as EntryBarred).why, const BarredByService(EntryRefusalKnown.deviceRemoved));
    await until(() => !device.kept.containsKey(WayIn.serviceKey));
    expect(place.texts, isEmpty);

    final next = made();
    await next.start();
    expect(next.now, isA<WayAsking>());
    expect(place.texts, isEmpty);
  });

  test('a device that is removed while it is open has nothing left either, and comes back by a new link', () async {
    await pair();
    final way = made();
    await way.start();
    await until(() => clientOn(way).state.space != null);
    service.remove();
    await until(() => place.texts.isEmpty && !device.kept.containsKey(WayIn.serviceKey));
    await way.use(readPairingLink(service.link('D' * 22))!);
    await until(() => clientOn(way).state.entry is EntryNaming);
    clientOn(way).enter('Mac da Lia');
    await until(() => clientOn(way).state.space != null);
    expect(place.texts.keys, [service.origin]);
  });

  test('one that could not forget asks again at the next start, and forgets then', () async {
    await pair();
    service.remove();
    place.forgetFails = SafeTrouble.shut;
    final way = made();
    await way.start();
    await until(() => place.asked.contains('forget'));
    await pumpEventQueue();
    expect(device.kept, contains(WayIn.serviceKey));
    close(way);
    place.forgetFails = null;
    await made().start();
    await until(() => place.texts.isEmpty);
  });

  test('a place that does not open erases nothing, asks nobody, and is tried again', () async {
    await pair();
    final before = {...place.texts};
    device.kept['foldbots.newBot ${service.origin}'] = 'a draft';
    final kept = {...device.kept};
    service.asked.clear();
    place
      ..readFails = SafeTrouble.shut
      ..asked.clear();
    final way = made();
    await way.start();
    expect(way.now, isA<WayShut>().having((it) => it.trouble, 'trouble', SafeTrouble.shut));
    expect(place.asked, ['read']);
    expect(place.texts, before);
    expect(device.kept, kept);
    expect(service.asked, isEmpty);

    place.readFails = null;
    await way.tryAgain();
    await until(() => clientOn(way).state.space != null);
    expect(place.texts, before);
  });

  test('a fault in the place is one that did not open, and never leaves the app connecting', () async {
    await pair();
    final before = {...place.texts};
    place.breaks = StateError('secret');
    for (final link in [null, service.link('D' * 22)]) {
      final way = made();
      await way.start();
      if (link != null) await way.use(readPairingLink(link)!);
      expect(way.now, isA<WayShut>().having((it) => it.trouble, 'trouble', SafeTrouble.shut));
      expect(place.texts, before);
      expect(device.kept[WayIn.serviceKey], service.origin);
    }
    place.breaks = null;
    final way = made();
    await way.start();
    await until(() => clientOn(way).state.space != null);
  });

  test('a fault in the place of a new device lets it ask for a link', () async {
    place.breaks = StateError('secret');
    final way = made();
    await way.start();
    expect(way.now, isA<WayAsking>());
  });

  test('an address that is none, in a file that somebody broke, asks for a link', () async {
    for (final kept in ['//machine', 'file:///etc', 'oi', '']) {
      device.kept[WayIn.serviceKey] = kept;
      final way = made();
      await way.start();
      expect(way.now, isA<WayAsking>(), reason: kept);
    }
  });

  test('a link waits for the place to open, and is not used before', () async {
    final way = made();
    await way.start();
    place.readFails = SafeTrouble.shut;
    await way.use(readPairingLink(service.link())!);
    expect(way.now, isA<WayShut>());
    expect(service.asked, isEmpty);
    place.readFails = null;
    await way.tryAgain();
    await until(() => clientOn(way).state.entry is EntryNaming);
  });

  test('with no safe place it says so, lets the owner in, and keeps nothing', () async {
    place
      ..readFails = SafeTrouble.noPlace
      ..writeFails = SafeTrouble.noPlace;
    final way = made();
    await way.start();
    expect(way.now, isA<WayAsking>().having((it) => it.keeps, 'keeps', isFalse));
    await way.use(readPairingLink(service.link())!);
    expect((way.now as WayOpen).mustSay, isFalse, reason: 'it said so already');
    await until(() => clientOn(way).state.entry is EntryNaming);
    clientOn(way).enter('Mac da Lia');
    await until(() => clientOn(way).state.space != null);
    expect(place.texts, isEmpty);
    expect(device.kept.keys.where((key) => key == WayIn.serviceKey), isEmpty);
  });

  test('a place that reads, and has no room for a login, is told before the link is used', () async {
    // As a release for the Mac may be, whose keychain says that it has nothing and refuses to keep anything.
    place.writeFails = SafeTrouble.noPlace;
    final way = made();
    await way.start();
    expect(way.now, isA<WayAsking>().having((it) => it.keeps, 'keeps', isTrue));
    await way.use(readPairingLink(service.link())!);
    expect((way.now as WayOpen).mustSay, isTrue);
    way.said();
    expect((way.now as WayOpen).mustSay, isFalse);
    await until(() => clientOn(way).state.entry is EntryNaming);
    expect(service.asked, isNot(contains('/pair')));
    clientOn(way).enter('Mac da Lia');
    await until(() => clientOn(way).state.space != null);
    expect(device.kept, isNot(contains(WayIn.serviceKey)));
  });

  test('a login that the place never says it kept lets the owner in until the app closes, and is told', () async {
    final way = made(patience: const Duration(milliseconds: 50));
    await way.start();
    await way.use(readPairingLink(service.link())!);
    await until(() => clientOn(way).state.entry is EntryNaming);
    place.hangs.add('write');
    clientOn(way).enter('Mac da Lia');
    await until(() => clientOn(way).state.space != null);
    expect((way.now as WayOpen).mustSay, isTrue);
    expect(device.kept, isNot(contains(WayIn.serviceKey)));

    // The next link does not wait for the dead one.
    final other = await PairService.open();
    addTearDown(other.close);
    place.hangs.clear();
    await way.use(readPairingLink(other.link())!);
    await until(() => clientOn(way).state.entry is EntryNaming);
    clientOn(way).enter('Mac da Lia');
    await until(() => clientOn(way).state.space != null && device.kept.containsKey(WayIn.serviceKey));
    expect((way.now as WayOpen).mustSay, isFalse);
    expect(device.kept[WayIn.serviceKey], other.origin);
  });

  test('a place that is gone since does not lose the address of the service', () async {
    await pair();
    place.readFails = SafeTrouble.noPlace;
    final way = made();
    await way.start();
    expect(way.now, isA<WayShut>().having((it) => it.trouble, 'trouble', SafeTrouble.noPlace));
    expect(device.kept[WayIn.serviceKey], service.origin);
    expect(place.texts, isNotEmpty);
  });

  test('a link to another service gets nothing of the first one', () async {
    await pair();
    final first = place.texts[service.origin];
    final other = await PairService.open();
    addTearDown(other.close);
    final way = made();
    await way.start();
    await way.use(readPairingLink(other.link())!);
    await until(() => clientOn(way).state.entry is EntryNaming);
    expect(place.texts[service.origin], first);
    final keys = place.texts.values.map((text) => RegExp('"key":"([^"]+)"').firstMatch(text)![1]).toSet();
    expect(keys, hasLength(2));
    expect(device.kept[WayIn.serviceKey], service.origin, reason: 'the other did not let it in yet');
  });

  test('an address with no login, as a backup brings it to another phone, asks for a link', () async {
    device.kept[WayIn.serviceKey] = service.origin;
    final way = made();
    await way.start();
    expect(way.now, isA<WayAsking>());
    expect(service.asked, isEmpty);
    expect(place.texts, isEmpty);
  });

  test('the computer that is asked is the one that the page shows, whatever its name', () async {
    for (final shown in ['machine.example-tailnet.ts.net', 'machine.example-tailnet.ts.net:8443', 'other.example']) {
      final asked = <Uri>[];
      await HttpOverrides.runWithHttpOverrides(() async {
        final way = made();
        await way.start();
        final link = readPairingLink('https://$shown/pair#${'C' * 22}')!;
        expect(link.service.authority, shown);
        await way.use(link);
        expect(clientOn(way).origin, 'https://$shown');
        await until(() => asked.isNotEmpty);
        close(way);
      }, _Nobody(asked));
      expect(asked.map((it) => it.authority).toSet(), {shown});
      expect(asked.map((it) => it.scheme).toSet(), {'https'});
    }
  });

  test('a second press of one link opens one client', () async {
    final way = made();
    await way.start();
    final link = readPairingLink(service.link())!;
    await Future.wait([way.use(link), way.use(link)]);
    await until(() => clientOn(way).state.entry is EntryNaming);
    expect(service.asked, ['/session']);
  });
}

/// A network with nobody on it, which notes who is asked for. Nothing leaves this computer.
final class _Nobody extends HttpOverrides {
  _Nobody(this.asked);
  final List<Uri> asked;

  @override
  HttpClient createHttpClient(SecurityContext? context) => _NobodyClient(asked);
}

final class _NobodyClient implements HttpClient {
  _NobodyClient(this._asked);
  final List<Uri> _asked;

  @override
  Future<HttpClientRequest> openUrl(String method, Uri url) {
    _asked.add(url);
    return Future.error(const SocketException('nobody'));
  }

  @override
  Future<HttpClientRequest> postUrl(Uri url) => openUrl('POST', url);
  @override
  Future<HttpClientRequest> getUrl(Uri url) => openUrl('GET', url);
  @override
  void close({bool force = false}) {}

  /// How it is set up is nothing here.
  @override
  Object? noSuchMethod(Invocation it) => null;
}
