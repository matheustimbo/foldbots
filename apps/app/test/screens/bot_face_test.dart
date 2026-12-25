import 'package:app/routes/history_memory.dart';
import 'package:app/routes/route.dart';
import 'package:app/ui/avatar.dart' show lookOf;
import 'package:app/ui/press.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldies_flutter/foldies_flutter.dart'
    show Foldie, FoldieEyes, FoldiePaint, FoldieShape, FoldieState, ptBR;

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

  testWidgets('changes in sight, by part, commits on Pronto, and cancels on Voltar', (tester) async {
    final (served, history) = await open(tester, at: FixedRoute.newBot);
    final initial = served.client.state.draft!.look;
    await tester.does(button('Mudar o rosto'));
    expect(history.hash, '#/novo-bot/rosto');
    await tester.does(button('Olhos'));
    await tester.does(button(ptBR.eyes[FoldieEyes.line.index]));
    // Uncommitted until Pronto.
    expect(served.client.state.draft!.look, initial);
    await tester.does(button('Jeito'));
    await tester.does(button(RegExp('^Calmo')));
    expect(
      shown(tester).look,
      lookOf(
        Look(
          shape: initial.shape,
          color: initial.color,
          eyes: EyesKnown.line,
          mouth: initial.mouth,
          cheek: initial.cheek,
          temperament: TemperamentKnown.calm,
        ),
      ),
    );
    expect(served.client.state.draft!.look, initial);
    await tester.does(button('Pronto'));
    expect(history.hash, '#/novo-bot');
    final committed = served.client.state.draft!.look;
    expect((committed.eyes, committed.temperament), (EyesKnown.line, TemperamentKnown.calm));
    expect(isFocused(tester, button('Mudar o rosto')), isTrue);

    // Going back cancels uncommitted face edits and leaves the draft intact.
    await tester.does(button('Mudar o rosto'));
    await tester.does(button('Cor'));
    await tester.does(button(ptBR.paints[FoldiePaint.sun.index]));
    expect(shown(tester).look.paint, FoldiePaint.sun);
    await tester.does(button('Voltar'));
    expect(history.hash, '#/novo-bot');
    expect(served.client.state.draft!.look, committed);
  });

  testWidgets('morphs shape and paint smoothly and survives rapid interruption and reduced motion', (tester) async {
    final (served, _) = await open(tester);
    final initialShape = lookOf(served.client.state.draft!.look).shape;
    final targetA = FoldieShape.values.firstWhere((s) => s != initialShape);
    final targetB = FoldieShape.values.firstWhere((s) => s != initialShape && s != targetA);
    await tester.tap(button(ptBR.shapes[targetA.index]));
    await tester.pump(const Duration(milliseconds: 120));
    // Interrupt mid-morph with another shape.
    await tester.tap(button(ptBR.shapes[targetB.index]));
    await tester.pump(const Duration(milliseconds: 120));
    await tester.pumpAndSettle();
    expect(shown(tester).look.shape, targetB);
    expect(tester.takeException(), isNull);

    // With reduced motion, resolves directly to the target Foldie.
    tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(disableAnimations: true);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    await tester.pump();
    await tester.tap(button(ptBR.shapes[targetA.index]));
    await tester.pump();
    expect(shown(tester).look.shape, targetA);
  });

  testWidgets('has its six parts in tabs, which the arrows go through, and one stop of the Tab key', (tester) async {
    await open(tester);
    bool isOn(String name) => tester.widget<Press>(button(name)).selected ?? false;
    expect(
      [
        for (final name in ['Forma', 'Cor', 'Olhos', 'Boca', 'Detalhe', 'Jeito']) isOn(name),
      ],
      [true, false, false, false, false, false],
    );
    final bar = tester.getSemantics(find.bySemanticsLabel('Partes do rosto'));
    expect(bar.role, SemanticsRole.tabBar);
    bool isPassed(String name) => tester.widget<Press>(button(name)).focusNode!.skipTraversal;
    expect((isPassed('Forma'), isPassed('Cor')), (false, true));
    tester.widget<Press>(button('Forma')).focusNode!.requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
    await tester.pumpAndSettle();
    expect((isOn('Jeito'), isFocused(tester, button('Jeito'))), (true, true));
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.pumpAndSettle();
    expect((isOn('Forma'), isFocused(tester, button('Forma'))), (true, true));
  });

  testWidgets('keeps its tabs on wide windows too, with five columns', (tester) async {
    await open(tester, size: const Size(1440, 1000));
    expect(find.bySemanticsLabel('Partes do rosto'), findsOneWidget);
    for (final part in ['Forma', 'Cor', 'Olhos', 'Boca', 'Detalhe', 'Jeito']) {
      expect(find.text(part), findsOneWidget, reason: part);
    }
  });

  for (final size in [phone, three]) {
    testWidgets('is drawn at random, and keeps how it moves, at ${size.width.round()}', (tester) async {
      final (served, _) = await open(tester, size: size);
      final before = served.client.state.draft!.look;
      await tester.does(button('Sortear'));
      await tester.does(button('Pronto'));
      final look = served.client.state.draft!.look;
      expect(look, isNot(same(before)));
      expect(look.temperament, before.temperament);
    });
  }

  testWidgets('stays in sight while its parts scroll, with a 60 px preview on low screens', (tester) async {
    await open(tester, size: const Size(390, 480));
    final preview = find.descendant(of: find.byKey(const ValueKey('the face of a bot')), matching: find.byType(Foldie));
    expect(tester.getSize(preview).height, 60);
    final top = tester.getTopLeft(preview).dy;
    await tester.does(button('Cor'));
    await tester.ensureVisible(button(ptBR.paints.last));
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(preview).dy, moreOrLessEquals(top, epsilon: 1));
  });

  testWidgets('of a bot that is there commits on Pronto, cancels on back, and a paused one looks it', (tester) async {
    final (served, history) = await open(
      tester,
      state: oficina(paused: true),
      at: EditBotRoute(EditPart.face, botNamed('Íris')),
    );
    expect(shown(tester).state, FoldieState.paused);
    await tester.does(button('Jeito'));
    await tester.does(button(RegExp('^Calmo')));
    expect(served.client.state.edit!.changes.look, isNull);
    await tester.does(button('Voltar'));
    expect(history.hash, EditBotRoute(EditPart.all, botNamed('Íris')).hash);
    expect(served.client.state.edit!.changes.look, isNull);

    await tester.go(EditBotRoute(EditPart.face, botNamed('Íris')));
    await tester.does(button('Jeito'));
    await tester.does(button(RegExp('^Calmo')));
    await tester.does(button('Pronto'));
    expect(history.hash, EditBotRoute(EditPart.all, botNamed('Íris')).hash);
    expect(served.client.state.edit!.changes.look!.temperament, TemperamentKnown.calm);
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
      await tester.does(button('Jeito'));
      await tester.ensureVisible(button(RegExp('^Curioso')));
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
    });
  }
}
