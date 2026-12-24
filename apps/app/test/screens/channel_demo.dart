import 'dart:async';

import 'package:app/app.dart';
import 'package:app/platform/device_native.dart' if (dart.library.js_interop) 'package:app/platform/device_web.dart';
import 'package:app/routes/history_memory.dart' if (dart.library.js_interop) 'package:app/routes/history_web.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../kit.dart';
import 'channel_kit.dart';

typedef _Scene = ({ClientState Function() state, List<FutureOr<void> Function(FakeClient client)> steps});

ClientState _many() => lume(
  bots: [
    for (var n = 1; n <= conversationsMax - 2; n++)
      bot('Bot $n', job: 'Trabalho $n', color: BotColorKnown.values[n % BotColorKnown.values.length]),
  ],
  channels: [
    channel('site', 'site', ['Bot 1', 'Bot 2']),
  ],
);

void _fill(FakeClient client, String name, Iterable<String> bots) => client.changeChannel(
  (draft) => bots.fold(draft.copyWith(name: name), (draft, bot) => toggled(draft, botNamed(bot))),
);

/// The states of the pages of a channel, by the names that `apps/web/scripts/channels.mjs` gives them.
final Map<String, _Scene> _scenes = {
  'canal': (state: lume, steps: []),
  'canal-metade': (state: lume, steps: [(client) => _fill(client, 'abertura', byJob.take(3))]),
  'canal-cheio': (state: lume, steps: [(client) => _fill(client, 'abertura', byJob.take(8))]),
  'canal-comprido': (
    state: lume,
    steps: [
      (client) => _fill(client, 'legendas e textos das paredes de todas as salas da exposição de inverno, parte 2', [
        ...byJob.take(4),
      ]),
    ],
  ),
  'canal-nome': (state: lume, steps: [(client) => _fill(client, 'Site', byJob.take(2)), (_) => _tap('Criar canal')]),
  'canal-criando': (
    state: lume,
    steps: [(client) => _fill(client, 'abertura', byJob.take(3)), (client) => client.saveChannel()],
  ),
  'canal-recusado': (
    state: lume,
    steps: [
      (client) => _fill(client, 'abertura', byJob.take(3)),
      (client) => client.saveChannel(),
      (client) => client.reject(client.idOf<MakeChannel>(), CommandRejectionKnown.tooMany),
    ],
  ),
  'canal-poucos': (state: () => lume(bots: team(['Vega']), channels: []), steps: []),
  'canal-sem-bot': (state: () => lume(bots: team([]), channels: []), steps: []),
  'mais-canal': (state: () => crowded(lume()), steps: []),
  'canal-editar': (state: lume, steps: []),
  'canal-mudou': (
    state: lume,
    steps: [
      (client) => _fill(client, 'sites', ['Pipa']),
    ],
  ),
  'canal-apagar': (state: lume, steps: [(_) => _tap('Apagar o canal')]),
  'canal-apagar-confirma': (state: lume, steps: [(_) => _tap('Apagar o canal'), (_) => _tap('Apagar #')]),
  'canal-nao-apagado': (
    state: lume,
    steps: [
      (_) => _tap('Apagar o canal'),
      (client) => client.removeChannel(site),
      (client) => client.reject(client.idOf<RemoveChannel>(), CommandRejectionKnown.invalid),
    ],
  ),
  'many': (state: _many, steps: []),
};

/// A finger on the control with these words, once it is there.
Future<void> _tap(String words) async {
  Element? found;
  void look(Element element) {
    if (element.widget case Text(:final data, :final textSpan)) {
      final text = (data ?? textSpan!.toPlainText()).replaceAll(RegExp('[\u2068\u2069]'), '');
      if (text.startsWith(words)) found = element;
    }
    element.visitChildren(look);
  }

  while (found == null) {
    WidgetsBinding.instance.rootElement!.visitChildren(look);
    if (found == null) await Future<void>.delayed(const Duration(milliseconds: 100));
  }
  final place = found!;
  unawaited(Scrollable.ensureVisible(place, alignment: 0.6));
  WidgetsBinding.instance.addPostFrameCallback((_) {
    final box = place.findRenderObject()! as RenderBox;
    final at = box.localToGlobal(box.size.center(Offset.zero));
    GestureBinding.instance
      ..handlePointerEvent(PointerDownEvent(pointer: 77, position: at))
      ..handlePointerEvent(PointerUpEvent(pointer: 77, position: at));
  });
  WidgetsBinding.instance.scheduleFrame();
}

/// The pages of a channel, to look at and to measure, each state at an address of its own:
///
///   flutter build web --release --wasm --no-web-resources-cdn -t test/screens/channel_demo.dart --output BUILD
///   dart run tool/shots.dart BUILD FOLDER '?state=canal-metade#/novo-canal' '?state=canal-mudou#/c/site/editar'
Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  final scene = _scenes[Uri.base.queryParameters['state']] ?? _scenes['canal']!;
  final client = FakeClient(scene.state());
  runApp(FoldBotsApp(client: client, history: deviceHistory(), device: openDevice()));
  for (final step in scene.steps) {
    await Future<void>.delayed(const Duration(milliseconds: 600));
    await step(client);
  }
}
