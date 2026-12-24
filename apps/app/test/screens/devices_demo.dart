import 'dart:async';

import 'package:app/app.dart';
import 'package:app/platform/device_native.dart' if (dart.library.js_interop) 'package:app/platform/device_web.dart';
import 'package:app/routes/history_memory.dart' if (dart.library.js_interop) 'package:app/routes/history_web.dart';
import 'package:app/routes/route.dart';
import 'package:app/routes/router.dart';
import 'package:app/screens/devices/device_row.dart';
import 'package:app/shell/shell.dart';
import 'package:app/ui/press.dart';
import 'package:app/words/time.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart' show LiveWidgetController, find;
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart' show bot;
import 'devices_kit.dart';

/// The pages of the owner's devices with made-up ones, to look at and to measure, each state by the name it has in
/// `apps/web/scripts/designed.mjs`. In a browser: `flutter run -t test/screens/devices_demo.dart`, and then
/// `?state=remover#/ajustes/aparelhos`. Elsewhere `--dart-define=state=remover` picks one.
void main() {
  WidgetsFlutterBinding.ensureInitialized();
  deviceNow = () => now;
  const asked = String.fromEnvironment('state', defaultValue: 'doze');
  final name = Uri.base.queryParameters['state'] ?? asked;
  final (devices, me) = switch (name) {
    'um' => (devicesOf('one'), 'pc'),
    'quatro' || 'falhou' => (devicesOf('four'), 'cel'),
    'measure' => (manyDevices(), '0'),
    _ when name.startsWith('link') => (devicesOf('four'), 'cel'),
    _ when name.startsWith('av') => (devicesOf('blue'), 'cel'),
    _ => (devicesOf('twelve'), 'note'),
  };
  var state = withDevices(devices, me: me);
  if (name.startsWith('av')) {
    FolderNotice notice(String id, String folder, int waiting) => FolderNotice(
      noticeId: FolderNoticeId(id),
      clientId: deviceId('blue'),
      deviceName: 'Telefone azul',
      folderName: FolderName(folder),
      at: Timestamp(now.subtract(const Duration(minutes: 4)).toUtc().toIso8601String()),
      waiting: waiting,
    );
    state = state.copyWith(
      bots: [
        bot('Bento', paused: false, folderNotice: name == 'av-varios' ? notice('n2', 'Áudios', 2) : null),
        bot('Pipa', paused: false, folderNotice: notice('n1', 'convites', 0)),
      ],
    );
  }
  final client = FakeClient(state);
  runApp(FoldBotsApp(client: client, history: deviceHistory(), device: openDevice()));
  unawaited(_reach(name, client));
}

final _hand = LiveWidgetController(WidgetsBinding.instance);
Future<void> _wait(int ms) => Future<void>.delayed(Duration(milliseconds: ms));

Future<void> _tap(String text) async {
  await _hand.ensureVisible(says(text).last);
  await _wait(60);
  await _hand.tap(says(text).last);
  await _wait(60);
}

Future<void> _open(String key) async {
  final row = find.descendant(of: find.byKey(ValueKey(deviceId(key))), matching: find.byType(Press)).first;
  await _hand.ensureVisible(row);
  await _wait(60);
  await _hand.tap(row);
  await _wait(60);
}

Future<void> _remove(String key) async {
  await _open(key);
  await _tap('Remover');
  await _wait(700);
  // Where it is: a button that moves asks no more.
  await _hand.tap(says('Confirmar: remover'));
  await _wait(60);
}

Future<void> _reach(String name, FakeClient client) async {
  await _wait(300);
  final router = RouterScope.of(find.byType(Shell).evaluate().single);
  router.go(name.startsWith('av') ? FixedRoute.notMine : FixedRoute.devices, beside: false);
  if (name.startsWith('av')) return;
  while (find.byType(DeviceRow).evaluate().isEmpty) {
    await _wait(50);
  }
  await _wait(400);
  if (name.startsWith('quem')) await _tap('Quem deixou entrar');
  switch (name) {
    case 'aberto' || 'quem-aberto':
      await _open('officeCel');
    case 'remover' || 'quem-remover':
      await _open('officeCel');
      await _tap('Remover');
    case 'depois' || 'quem-depois':
      await _remove('officeCel');
      client.removes();
    case 'falhou':
      await _remove('kitchen');
      client.reject(client.idOf<RemoveDevice>(), CommandRejectionKnown.invalid);
    case 'measure':
      await _measure();
    case _ when name.startsWith('link'):
      await _tap('Adicionar aparelho');
      client.makesLink(
        address: name == 'link-here-only' ? 'http://localhost:4000' : 'https://lume.example-tailnet.ts.net',
      );
      await _wait(100);
      if (name == 'link-usado') client.letsIn('new', name: 'Celular novo');
      if (name == 'link-vencido') client.endsLink(const DeviceLinkEndingExpired());
  }
}

/// What the page costs: its first frame, a long scroll there and back, each device opened, and a word of the service.
Future<void> _measure() async {
  final all = <String, List<FrameTiming>>{};
  var part = 'nothing';
  SchedulerBinding.instance.addTimingsCallback((timings) => all.putIfAbsent(part, () => []).addAll(timings));
  Future<void> of(String name, Future<void> Function() does) async {
    part = name;
    await does();
    await _wait(1200);
  }

  final list = Scrollable.of(find.byType(DeviceRow).evaluate().first).position;
  await of('scroll', () async {
    for (var i = 0; i < 3; i++) {
      await list.animateTo(list.maxScrollExtent, duration: const Duration(milliseconds: 1500), curve: Curves.linear);
      await list.animateTo(0, duration: const Duration(milliseconds: 1500), curve: Curves.linear);
    }
  });
  await of('open', () async {
    for (var i = 0; i < 20; i++) {
      await _open('${i + 2}');
    }
  });
  await of('order', () async {
    list.jumpTo(0);
    for (var i = 0; i < 10; i++) {
      await _tap(i.isEven ? 'Quem deixou entrar' : 'Usados há pouco');
    }
  });
  String ms(List<Duration> times, double at) {
    final sorted = [...times]..sort();
    return (sorted[((sorted.length - 1) * at).round()].inMicroseconds / 1000).toStringAsFixed(1);
  }

  for (final MapEntry(key: name, value: timings) in all.entries) {
    if (timings.isEmpty || name == 'nothing') continue;
    final build = [for (final t in timings) t.buildDuration];
    final raster = [for (final t in timings) t.rasterDuration];
    // The one line that is read by whoever measures.
    // ignore: avoid_print
    print(
      'MEASURE $name: ${timings.length} frames; build p50 ${ms(build, .5)} p90 ${ms(build, .9)} worst ${ms(build, 1)} ms; '
      'raster p50 ${ms(raster, .5)} p90 ${ms(raster, .9)} worst ${ms(raster, 1)} ms',
    );
  }
}
