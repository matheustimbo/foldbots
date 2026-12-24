import 'dart:async';

import 'package:app/app.dart';
import 'package:app/platform/device_native.dart' if (dart.library.js_interop) 'package:app/platform/device_web.dart';
import 'package:app/routes/history_memory.dart' if (dart.library.js_interop) 'package:app/routes/history_web.dart';
import 'package:app/routes/route.dart';
import 'package:app/routes/router.dart';
import 'package:app/screens/deferred.dart';
import 'package:app/screens/update/update_screen.dart';
import 'package:app/shell/shell.dart';
import 'package:app/words/time.dart';
import 'package:app/words/words.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart' show LiveWidgetController, find;
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../kit.dart';
import 'devices_kit.dart' show says;
import 'talk/talk_kit.dart' as talk;
import 'update_kit.dart';

/// The updates with a made-up service, to look at, each state by the name it has in `apps/web/scripts/updating.mjs`.
/// In a browser: `flutter run -t test/screens/update_demo.dart`, and then `?state=montando`. Elsewhere
/// `--dart-define=state=montando` picks one.
void main() {
  WidgetsFlutterBinding.ensureInitialized();
  deviceNow = () => updateNow;
  final name = Uri.base.queryParameters['state'] ?? const String.fromEnvironment('state', defaultValue: 'oferta');
  final (update, place) = _states[name]!;
  final working = name.startsWith('oferta') ? 2 : 0;
  final client = FakeClient(
    updating(
      updates[update]!(),
      bots: [
        for (final (i, (name, color)) in _bots.indexed)
          bot(name, color: color, activity: i < working ? BotActivityKnown.working : BotActivityKnown.idle),
      ],
    ),
  );
  if (place == _Place.talk) {
    final bento = talk.bento().state;
    client.change(
      (state) => bento.copyWith(
        clientId: (me.clientId,),
        space: (state.space,),
        bots: [for (final each in bento.bots) Bot.fromJson(each.toJson()..['role'] = 'Triagem de issues')],
        update: updates[update]!(),
      ),
    );
  }
  if (name.startsWith('aviso')) {
    client.change(
      (state) => state.copyWith(
        update: held(
          notices: [
            UpdateNotice(
              noticeId: const UpdateNoticeId('u1'),
              clientId: notebook.clientId,
              deviceName: notebook.deviceName,
              at: Timestamp(updateNow.subtract(const Duration(minutes: 1)).toUtc().toIso8601String()),
              waiting: 0,
            ),
          ],
        ),
      ),
    );
  }
  if (update == 'changing' || update == 'late') {
    client.change((state) => state.copyWith(status: ConnectionStatus.offline));
  }
  runApp(FoldBotsApp(client: client, history: deviceHistory(), device: openDevice()));
  unawaited(_reach(name, place, client));
}

enum _Place { page, settings, start, talk }

const _states = {
  'linha': ('current', _Place.settings),
  'linha-nova': ('offer', _Place.settings),
  'procurando': ('looking', _Place.page),
  'igual': ('current', _Place.page),
  'semresposta': ('noAnswer', _Place.page),
  'oferta': ('offer', _Place.page),
  'oferta-cinco': ('offerFive', _Place.page),
  'oferta-confirma': ('offer', _Place.page),
  'baixando': ('fetching', _Place.page),
  'montando': ('building', _Place.page),
  'cancelada': ('left', _Place.page),
  'outro-montando': ('otherBuilding', _Place.page),
  'aviso': ('current', _Place.start),
  'aviso-conversa': ('current', _Place.talk),
  'trocando': ('changing', _Place.page),
  'troca-inicio': ('changing', _Place.start),
  'troca-conversa': ('changing', _Place.talk),
  'demorando': ('late', _Place.page),
  'demora-conversa': ('late', _Place.talk),
  'pronto': ('done', _Place.page),
  'pronto-texto': ('building', _Place.talk),
  // Not in the React app: a part of the page is gone, and no other version came.
  'falta-texto': ('current', _Place.talk),
  'falhou-espaco': ('failedNoRoom', _Place.page),
  'falhou-historico': ('historyChanged', _Place.page),
  'falhou-tres': ('failedThreeTimes', _Place.page),
  'falhou-inicio': ('failedNoRoom', _Place.start),
  'voltou': ('wentBack', _Place.page),
  'computador': ('computer', _Place.page),
};

final _bots = [
  for (final (i, name) in ['Bento', 'Coral', 'Musgo', 'Pipa'].indexed) (name, BotColorKnown.values[i]),
];

final _hand = LiveWidgetController(WidgetsBinding.instance);
Future<void> _wait(int ms) => Future<void>.delayed(Duration(milliseconds: ms));

Future<void> _reach(String name, _Place place, FakeClient client) async {
  await _wait(300);
  RouterScope.of(find.byType(Shell).evaluate().single).go(switch (place) {
    _Place.page => FixedRoute.update,
    _Place.settings => FixedRoute.settings,
    _Place.start => FixedRoute.home,
    _Place.talk => const TalkRoute(talk.talkId),
  }, beside: false);
  if (place == _Place.page) {
    while (find.byType(UpdateScreen).evaluate().isEmpty) {
      await _wait(50);
    }
  }
  await _wait(400);
  if (name == 'oferta-confirma') {
    await _hand.ensureVisible(says(t.update.offer.start));
    await _wait(100);
    await _hand.tap(says(t.update.offer.start));
  }
  if (!name.contains('texto')) return;
  while (find.byType(EditableText).evaluate().isEmpty) {
    await _wait(50);
  }
  const text = 'Pode fechar as três issues repetidas de ontem?';
  _hand
      .state<EditableTextState>(find.byType(EditableText))
      .updateEditingValue(
        const TextEditingValue(
          text: text,
          selection: TextSelection.collapsed(offset: text.length),
        ),
      );
  await _wait(300);
  if (name == 'falta-texto') {
    return GoneParts.maybeOf(find.byType(EditableText).evaluate().single)!.add(Part(() async {}));
  }
  client.change((state) => state.copyWith(update: updates['done']!().copyWith(first: versionNow, hasArrived: false)));
}
