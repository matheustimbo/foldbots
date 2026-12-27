import 'dart:async';
import 'dart:ui' show AppExitResponse;

import 'package:app/routes/history_memory.dart';
import 'package:app/routes/route.dart';
import 'package:app/words/words.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../app_kit.dart' hide AppOf;
import 'bots_kit.dart';

/// Who leaves the page that edits a bot, with changes, is asked about them.
void main() {
  setUpAll(loadFonts);
  final iris = botNamed('Íris');
  final page = EditBotRoute(EditPart.all, iris);
  const save = 'Salvar e sair';
  const stay = 'Continuar editando';
  const leave = 'Sair sem salvar';
  const job = 'Função';

  Future<(Served, MemoryHistory)> open(
    WidgetTester tester, {
    ClientState? state,
    Size size = phone,
    double textScale = 1,
    AppRoute? at,
  }) async {
    final served = Served(state ?? oficina());
    final history = await showApp(
      tester,
      client: served.client,
      size: size,
      at: FixedRoute.home.hash,
      textScale: textScale,
    );
    tester.router.go(at ?? page, beside: false);
    await settle(tester, served);
    return (served, history);
  }

  Future<void> moves(WidgetTester tester, Served served) async {
    if (!isOpen(tester, RegExp('^Pasta no computador'))) {
      await tester.does(button(RegExp('^Pasta no computador')), served);
    }
    await tester.does(button('Trocar a pasta'), served);
    await tester.does(button('cartazes'), served);
    await tester.does(button('Usar “cartazes”'), served);
    await tester.pump(const Duration(seconds: 1));
  }

  Future<void> back(WidgetTester tester) => tester.does(button('Voltar'));

  /// A press on what cannot be taken back counts once the question was there for a moment.
  Future<void> presses(WidgetTester tester, Pattern name) async {
    await tester.pump(const Duration(milliseconds: 1100));
    await tester.does(button(name));
  }

  bool isAsked() => button(stay).evaluate().isNotEmpty;

  final ways = <String, Future<void> Function(WidgetTester tester, MemoryHistory history)>{
    'the arrow': (tester, _) => back(tester),
    'Escape': (tester, _) => tester.sendKeyEvent(LogicalKeyboardKey.escape),
    'the back of the device': (tester, _) => tester.binding.handlePopRoute(),
    'a link to another page': (tester, _) async => tester.router.go(TalkRoute(talkWith('Vega')), beside: false),
    'a link that takes its place': (tester, _) async => tester.router.go(FixedRoute.settings, beside: true),
    'the back of a browser': (_, history) async => history.back(),
  };

  for (final MapEntry(key: how, value: leaves) in ways.entries) {
    testWidgets('with a change asks, by $how, and the page stays as it was', (tester) async {
      final (served, history) = await open(tester);
      await tester.write(job, 'Avisos');
      await leaves(tester, history);
      await tester.pumpAndSettle();
      expect(isAsked(), isTrue);
      expect(history.hash, page.hash);
      sees(tester, 'Salvar a mudança em Íris?');
      sees(tester, 'Função Alertas → Avisos');
      await tester.does(button(stay));
      expect(isAsked(), isFalse);
      expect(writtenIn(tester, job), 'Avisos');
      expect(served.client.commandsOf<EditBot>(), isEmpty);
      // And it asks each time.
      await leaves(tester, history);
      await tester.pumpAndSettle();
      await presses(tester, leave);
      expect(history.hash, isNot(page.hash));
      sees(tester, 'Nada mudou em Íris.');
      expect(served.client.commandsOf<EditBot>(), isEmpty);
      await tester.hushed();
    });

    testWidgets('with no change leaves at once, by $how', (tester) async {
      final (_, history) = await open(tester);
      await tester.write(job, 'Avisos');
      await tester.write(job, 'Alertas');
      await leaves(tester, history);
      await tester.pumpAndSettle();
      expect(isAsked(), isFalse);
      expect(history.hash, isNot(page.hash));
      expect(button(leave), findsNothing);
    });
  }

  testWidgets('goes where the owner was going, once it is saved', (tester) async {
    final (served, history) = await open(tester);
    await tester.write(job, 'Avisos');
    tester.router.go(TalkRoute(talkWith('Vega')), beside: false);
    await tester.pumpAndSettle();
    await tester.does(button(save));
    expect(history.hash, page.hash, reason: 'the service did not answer yet');
    // In the question, and on the page behind it.
    expect(button('Salvando'), findsNWidgets(2));
    expect(served.client.commandsOf<EditBot>().single.job, 'Avisos');
    served.saves();
    await tester.pumpAndSettle();
    expect(history.hash, TalkRoute(talkWith('Vega')).hash);
    sees(tester, 'Salvo.');
    await tester.hushed();
  });

  testWidgets('what the service does not save stays on the page, which says why', (tester) async {
    final (served, history) = await open(tester);
    await tester.write(job, 'Avisos');
    await back(tester);
    await tester.does(button(save));
    served.refuse<EditBot>(CommandRejectionKnown.computerUnreachable);
    await tester.pumpAndSettle();
    expect(isAsked(), isFalse);
    expect(history.hash, page.hash);
    expect(writtenIn(tester, job), 'Avisos');
    sees(tester, 'Nada mudou. O que você preencheu continua aqui.');
  });

  testWidgets('shows each change from what to what', (tester) async {
    final (served, _) = await open(tester);
    await tester.write('Nome', 'Iná');
    await tester.write(job, 'Avisos');
    await tester.does(button('Sortear'));
    await tester.does(button(RegExp('^Modelo')));
    await tester.does(button(RegExp(r'^Sonnet 5\.6')));
    await moves(tester, served);
    await back(tester);
    for (final says in [
      'Salvar as 5 mudanças em Íris?',
      'Nome Íris → Iná',
      'Função Alertas → Avisos',
      'Rosto',
      'Pasta Projetos › convites → Projetos › cartazes',
      'Íris vai esquecer o que vocês conversaram.',
      'Modelo Opus 5.6 → Sonnet 5.6',
    ]) {
      sees(tester, says);
    }
    // What it forgets does not come back: a press of a double tap does nothing.
    await tester.does(button('Salvar e trocar a pasta'));
    expect(served.client.commandsOf<EditBot>(), isEmpty);
    await presses(tester, 'Salvar e trocar a pasta');
    expect(served.client.commandsOf<EditBot>().single.folder, isNotNull);
    served.saves();
    await tester.pumpAndSettle();
    await tester.hushed();
  });

  testWidgets('a double tap on the arrow does not throw away the changes', (tester) async {
    final (served, history) = await open(tester);
    await tester.write(job, 'Avisos');
    await back(tester);
    await tester.does(button(leave));
    expect(history.hash, page.hash);
    expect(served.client.state.edit!.changes.job, 'Avisos');
  });

  testWidgets('of a bot at work saves the rest, and says what it did not', (tester) async {
    final (served, history) = await open(tester);
    await moves(tester, served);
    await tester.write('Nome', 'Iná');
    served.does(BotActivityKnown.working);
    await tester.pumpAndSettle();
    await back(tester);
    sees(tester, 'Íris está trabalhando. Isto só muda com o trabalho terminado ou em pausa.');
    seesNot(tester, 'vai esquecer');
    await tester.does(button('Salvar o resto e sair'));
    final EditBot(:name, folder: moved) = served.client.commandsOf<EditBot>().single;
    expect((name, moved), ('Iná', null));
    served.saves();
    await tester.pumpAndSettle();
    expect(history.hash, '#/');
    sees(tester, 'Salvo, menos: pasta.');
    expect(hasBotEdit(served.client.state), isFalse);
    await tester.hushed();
  });

  testWidgets('of a bot at work, with nothing that can be saved now, offers to stay', (tester) async {
    final (served, history) = await open(tester);
    await moves(tester, served);
    served.does(BotActivityKnown.working);
    await tester.pumpAndSettle();
    await back(tester);
    sees(tester, 'Esta mudança ainda não pode ser salva');
    for (final name in [save, 'Salvar o resto e sair', 'Salvar e trocar a pasta']) {
      expect(button(name), findsNothing);
    }
    await presses(tester, leave);
    expect(history.hash, '#/');
    await tester.hushed();
  });

  testWidgets('with a name missing goes to the field, and saves nothing', (tester) async {
    final (served, history) = await open(tester);
    await tester.write('Nome', '');
    await back(tester);
    sees(tester, 'Nome Íris → (vazio)');
    await tester.does(button(save));
    expect(isAsked(), isFalse);
    expect(history.hash, page.hash);
    expect(isFocused(tester, field(RegExp('^Nome'))), isTrue);
    expect(served.client.commandsOf<EditBot>(), isEmpty);
    sees(tester, t.newBot.wrong.name.quick);
  });

  testWidgets('from the page of the face asks too, and among the pages of the bot does not', (tester) async {
    final (_, history) = await open(tester);
    await tester.write(job, 'Avisos');
    await tester.does(button('Mudar o rosto'));
    expect(isAsked(), isFalse);
    tester.router.go(FixedRoute.settings, beside: false);
    await tester.pumpAndSettle();
    expect(isAsked(), isTrue);
    expect(history.hash, page.at(EditPart.face).hash);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(isAsked(), isFalse);
    await back(tester);
    expect(isAsked(), isFalse);
    expect(history.hash, page.hash);
  });

  testWidgets('goes away when another device removes the bot', (tester) async {
    final (served, history) = await open(tester);
    await tester.write(job, 'Avisos');
    await back(tester);
    served.removes(iris);
    await tester.pumpAndSettle();
    expect(isAsked(), isFalse);
    expect(history.hash, '#/');
    await tester.hushed();
  });

  testWidgets('the window that closes asks, and closes once the owner said', (tester) async {
    await open(tester);
    Future<AppExitResponse> close() async {
      final answer = tester.binding.handleRequestAppExit();
      await tester.pumpAndSettle();
      return answer;
    }

    expect(await close(), AppExitResponse.exit);
    await tester.write(job, 'Avisos');
    expect(await close(), AppExitResponse.cancel);
    expect(isAsked(), isTrue);
    // The test's own binding answers a real request to close with an error.
    final closed = <Object>[];
    await runZonedGuarded(() => presses(tester, leave), (error, _) => closed.add(error));
    expect('${closed.single}', contains('Unexpected application exit request'));
    await tester.hushed();
  });

  testWidgets('the keyboard stays in the question, and goes back to where it was', (tester) async {
    await open(tester, size: side);
    await tester.showKeyboard(field(job));
    await tester.write(job, 'Avisos');
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    for (var i = 0; i < 7; i++) {
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pump();
      final inside = [save, stay, leave].where((name) => isFocused(tester, button(name)));
      expect(inside, hasLength(1), reason: 'step $i');
    }
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(isAsked(), isFalse);
    expect(isFocused(tester, field(job)), isTrue);
  });

  for (final (size, scale) in [(phone, 1.0), (phone, 2.0), (const Size(320, 480), 2.0), (side, 1.0), (three, 2.0)]) {
    testWidgets('fits at ${size.width.round()} with the text at $scale', (tester) async {
      final (served, _) = await open(tester, size: size, textScale: scale);
      served.client.changeEdit(
        (_, _) => const BotChanges(
          name: 'Um nome bem comprido para um bot',
          job: 'Avisos',
          strength: StrengthKnown.fastest,
          folder: PlacePick(FolderPath('Projetos/cartazes'), isNew: false),
        ),
      );
      await tester.pumpAndSettle();
      unawaited(tester.binding.handlePopRoute());
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      await tester.ensureVisible(button(leave));
      expect(button(leave).hitTestable(), findsOneWidget);
      expect(tester.takeException(), isNull);
    });
  }
}
