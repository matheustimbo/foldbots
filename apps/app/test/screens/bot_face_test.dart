import 'package:app/routes/history_memory.dart';
import 'package:app/routes/route.dart';
import 'package:app/ui/avatar.dart' show lookOf;
import 'package:app/ui/press.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldies_flutter/foldies_flutter.dart' show Foldie, FoldieEyes, FoldieState, ptBR;

import '../app_kit.dart' hide lookOf;
import 'bots_kit.dart';

/// The face of a bot, part by part: `face` of `new-bot.test.tsx`, and of `edit-bot.test.tsx`.
void main() {
  setUpAll(loadFonts);

  Future<(Served, MemoryHistory)> open(
    WidgetTester tester, {
    AppRoute at = FixedRoute.botFace,
    ClientState? state,
    Size size = phone,
    double textScale = 1,
  }) async {
    final served = Served(state ?? oficina());
    final history = await showApp(tester, client: served.client, size: size, at: at.hash, textScale: textScale);
    await settle(tester, served);
    return (served, history);
  }

  /// The bot of the page, and not those of the list beside it.
  Foldie shown(WidgetTester tester) => tester.widget<Foldie>(
    find.descendant(of: find.byKey(const ValueKey('the face of a bot')), matching: find.byType(Foldie)),
  );

  testWidgets('changes in sight, by part, and stays when the owner goes back', (tester) async {
    final (served, history) = await open(tester, at: FixedRoute.newBot);
    await tester.does(button('Mudar o rosto'));
    expect(history.hash, '#/novo-bot/rosto');
    await tester.does(button('Olhos'));
    await tester.does(button(ptBR.eyes[FoldieEyes.line.index]));
    expect(served.client.state.draft!.look.eyes, EyesKnown.line);
    await tester.does(button(RegExp('^Calmo')));
    final look = served.client.state.draft!.look;
    expect((look.eyes, look.temperament), (EyesKnown.line, TemperamentKnown.calm));
    expect(shown(tester).look, lookOf(look));
    await tester.does(button('Pronto'));
    expect(history.hash, '#/novo-bot');
    expect(isFocused(tester, button('Mudar o rosto')), isTrue);
  });

  testWidgets('has its parts in tabs, which the arrows go through, and one stop of the Tab key', (tester) async {
    await open(tester);
    bool isOn(String name) => tester.widget<Press>(button(name)).selected ?? false;
    expect(
      [
        for (final name in ['Forma', 'Olhos', 'Boca', 'Extra']) isOn(name),
      ],
      [true, false, false, false],
    );
    final bar = tester.getSemantics(find.bySemanticsLabel('Partes do rosto'));
    expect(bar.role, SemanticsRole.tabBar);
    bool isPassed(String name) => tester.widget<Press>(button(name)).focusNode!.skipTraversal;
    expect((isPassed('Forma'), isPassed('Olhos')), (false, true));
    tester.widget<Press>(button('Forma')).focusNode!.requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
    await tester.pumpAndSettle();
    expect((isOn('Extra'), isFocused(tester, button('Extra'))), (true, true));
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.pumpAndSettle();
    expect((isOn('Forma'), isFocused(tester, button('Forma'))), (true, true));
  });

  testWidgets('has every part in sight where the window is wide, and no tabs', (tester) async {
    await open(tester, size: const Size(1440, 1000));
    expect(find.bySemanticsLabel('Partes do rosto'), findsNothing);
    for (final part in ['Forma', 'Olhos', 'Boca', 'Extra', 'Cor', 'Temperamento']) {
      expect(find.text(part), findsOneWidget, reason: part);
    }
  });

  for (final size in [phone, three]) {
    testWidgets('is drawn at random, and keeps how it moves, at ${size.width.round()}', (tester) async {
      final (served, _) = await open(tester, size: size);
      final before = served.client.state.draft!.look;
      await tester.does(button('Sortear'));
      final look = served.client.state.draft!.look;
      expect(look, isNot(same(before)));
      expect(look.temperament, before.temperament);
    });
  }

  testWidgets('stays in sight while its parts scroll', (tester) async {
    await open(tester, size: const Size(390, 600));
    final top = tester.getTopLeft(find.byType(Foldie)).dy;
    await tester.ensureVisible(button(RegExp('^Calmo')));
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(find.byType(Foldie)).dy, moreOrLessEquals(top, epsilon: 1));
  });

  testWidgets('of a bot that is there is a change to it, and a paused one looks it', (tester) async {
    final (served, history) = await open(
      tester,
      state: oficina(paused: true),
      at: EditBotRoute(EditPart.face, botNamed('Íris')),
    );
    expect(shown(tester).state, FoldieState.paused);
    await tester.does(button(RegExp('^Calmo')));
    expect(served.client.state.edit!.changes.look!.temperament, TemperamentKnown.calm);
    await tester.does(button('Pronto'));
    expect(history.hash, EditBotRoute(EditPart.all, botNamed('Íris')).hash);
    expect(served.client.state.edit!.changes.look, isNotNull);
  });

  testWidgets('Escape and the back of the device go to the page of the bot', (tester) async {
    final (_, history) = await open(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(history.hash, '#/novo-bot');
    await tester.go(FixedRoute.botFace);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(history.hash, '#/novo-bot');
  });

  testWidgets('an event that the page does not show builds nothing of it again', (tester) async {
    final (served, _) = await open(tester);
    final page = find.byKey(const ValueKey('the face of a bot'));
    for (final event in <ClientState Function(ClientState)>[
      (s) => doing(s, 'Vega', BotActivityKnown.working),
      (s) => hears(s, talkWith('Vega'), said('chegou')),
    ]) {
      final rebuilt = await rebuiltBy(tester, () => served.client.change(event));
      expect(rebuilt.length, outside(rebuilt, page).length);
    }
  });

  for (final (size, scale) in [(phone, 1.0), (phone, 2.0), (halves, 1.0), (side, 1.0), (side, 2.0), (three, 1.0)]) {
    testWidgets('fits at ${size.width.round()} with the text at $scale', (tester) async {
      await open(tester, size: size, textScale: scale);
      expect(tester.takeException(), isNull);
      await tester.ensureVisible(button(RegExp('^Curioso')));
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
    });
  }
}
