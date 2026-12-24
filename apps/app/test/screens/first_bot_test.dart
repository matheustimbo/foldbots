import 'package:app/routes/history_memory.dart';
import 'package:app/routes/route.dart';
import 'package:app/routes/router.dart';
import 'package:app/screens/edit_bot/bot_stands.dart';
import 'package:app/screens/new_bot/first_bot.dart';
import 'package:app/ui/press.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';
import 'package:foldies_flutter/foldies_flutter.dart';

import '../app_kit.dart';
import 'bots_kit.dart';

/// The cards that the list and the conversation show of a bot that is to come, has just come, or does nothing:
/// `new-bot.test.tsx` and `edit-bot-rules.test.tsx`. Nothing here is on its page yet.
void main() {
  setUpAll(loadFonts);
  final nuno = bot('Nuno', job: 'Textos');

  Future<void> shows(
    WidgetTester tester,
    Widget child, {
    FakeClient? client,
    Size size = phone,
    double textScale = 1,
  }) => showWidget(
    tester,
    SingleChildScrollView(
      child: SizedBox(width: size.width, child: child),
    ),
    client: client,
    size: size,
    textScale: textScale,
  );

  group('a space with no bot', () {
    Future<(FakeClient, AppRouter)> open(
      WidgetTester tester, {
      bool hadBots = false,
      BotDraft Function(BotDraft)? draft,
      Size size = phone,
      double textScale = 1,
    }) async {
      final client = FakeClient(nobody(hadBots: hadBots));
      if (draft != null) {
        client
          ..openDraft()
          ..changeDraft((now, _) => draft(now));
      }
      final router = AppRouter(MemoryHistory('#/'));
      addTearDown(router.dispose);
      await shows(
        tester,
        RouterScope(router: router, child: const NoBotYet()),
        client: client,
        size: size,
        textScale: textScale,
      );
      await tester.pump();
      return (client, router);
    }

    testWidgets('that never had one says what a bot is, and opens the page that makes it', (tester) async {
      final (_, router) = await open(tester);
      sees(tester, 'Primeiro bot Este vai ser o seu primeiro bot. Um bot trabalha no seu computador');
      expect(tester.widget<Foldie>(find.byType(Foldie)).size, 96);
      expect(button('Começar de novo'), findsNothing);
      await tester.tap(button('Escolher o rosto'));
      expect(router.value, FixedRoute.newBot);
    });

    testWidgets('that had some asks for no first one', (tester) async {
      final (_, router) = await open(tester, hadBots: true);
      sees(tester, 'Novo bot Este espaço está vazio. Um nome e uma função bastam.');
      expect(find.byType(Foldie), findsNothing);
      await tester.tap(button('Criar um bot'));
      expect(router.value, FixedRoute.newBot);
    });

    testWidgets('keeps what the owner filled in, says what is missing, and forgets it when they ask', (tester) async {
      final (client, _) = await open(tester, draft: (now) => goOn(goOn(now.copyWith(name: 'Nuno'))));
      sees(tester, 'Nuno está esperando você. Faltam a função e a pasta. O que você respondeu está guardado.');
      expect(button('Continuar'), findsOneWidget);
      await tester.tap(button('Começar de novo'));
      await tester.pump();
      expect(client.state.draft, isNull);
      sees(tester, 'Pronto, do começo.');
      sees(tester, 'Este vai ser o seu primeiro bot.');
      await tester.pumpWidget(const SizedBox());
    });

    testWidgets('says when all that is left is to look and make it', (tester) async {
      await open(
        tester,
        draft: (now) => goOn(goOn(goOn(goOn(now.copyWith(name: 'Nuno', job: 'Textos'))))),
      );
      sees(tester, 'Só falta conferir e criar.');
    });

    for (final hadBots in [false, true]) {
      testWidgets('says that the bot is being made, and offers no way to begin again: had bots $hadBots', (
        tester,
      ) async {
        final (client, _) = await open(
          tester,
          hadBots: hadBots,
          draft: (now) => now.copyWith(name: 'Nuno', job: 'Textos', folder: (const FreshPick(),)),
        );
        client.makeBot();
        await tester.pump();
        sees(tester, 'Criando o bot Nuno está sendo criado. Isso pode levar um momento.');
        expect(button('Acompanhar'), findsOneWidget);
        expect(button('Começar de novo'), findsNothing);
      });
    }

    for (final (size, scale) in [(phone, 2.0), (const Size(320, 700), 2.0)]) {
      testWidgets('fits at ${size.width.round()} with the text at $scale', (tester) async {
        await open(
          tester,
          size: size,
          textScale: scale,
          draft: (now) => goOn(now.copyWith(name: 'Bartolomeu Cavalcanti')),
        );
        expect(tester.takeException(), isNull);
      });
    }
  });

  group('a bot that has just arrived', () {
    Future<List<String>> open(
      WidgetTester tester, {
      bool first = true,
      String? folder,
      String text = '',
      Bot? of,
    }) async {
      final taken = <String>[];
      await shows(
        tester,
        Arrived(
          bot: of ?? nuno,
          first: first,
          folder: folder == null ? null : FolderPath(folder),
          text: text,
          onTake: taken.add,
        ),
      );
      return taken;
    }

    List<String> requests(WidgetTester tester) => [
      for (final element in find.byType(Press).evaluate()) wordsIn(tester, find.byWidget(element.widget)),
    ];

    testWidgets('the first of all, offers what to ask by what it does, and marks the one that was taken', (
      tester,
    ) async {
      final taken = await open(tester, folder: 'FoldBots/textos', text: 'Escreva um convite para um almoço');
      sees(tester, 'Nuno chegou. Peça uma coisa pequena, para ver como funciona.');
      expect(requests(tester), hasLength(3));
      expect(button('Conte o que há nesta pasta'), findsNothing, reason: 'the app made the folder, and it is empty');
      expect(tester.widget<Press>(button('Escreva um convite para um almoço')).selected, isTrue);
      expect(tester.widget<Press>(find.byType(Press).last).selected, isFalse);
      await tester.tap(button('Escreva um convite para um almoço'));
      expect(taken, ['Escreva um convite para um almoço']);
    });

    testWidgets('in a folder that was there, is asked first what is in it', (tester) async {
      await open(tester, folder: 'Projetos/cartazes');
      expect(requests(tester).first, 'Conte o que há nesta pasta');
      expect(requests(tester), hasLength(3));
    });

    testWidgets('with a job of its own, is asked what fits any bot', (tester) async {
      await open(tester, of: bot('Nuno', job: 'Marés'));
      expect(requests(tester).first, 'Diga como você pode me ajudar');
    });

    testWidgets('one more, says where it works, when this app made it', (tester) async {
      await open(tester, first: false, folder: 'FoldBots/cartazes');
      sees(tester, 'Textos Nuno trabalha em FoldBots › cartazes. Peça a primeira coisa.');
      expect(find.byType(Press), findsNothing);
      await open(tester, first: false);
      seesNot(tester, 'trabalha em');
      sees(tester, 'Textos Peça a primeira coisa.');
    });
  });

  group('a bot that does nothing', () {
    testWidgets('says why over the field, and goes on from there when it is paused', (tester) async {
      var resumed = 0;
      await shows(tester, Held(says: 'Nuno está em pausa.', onResume: () => resumed++));
      sees(tester, 'Nuno está em pausa.');
      await tester.tap(button('Retomar'));
      expect(resumed, 1);
      await shows(tester, const Held(says: 'Nuno está em pausa.', onResume: null));
      expect(button('Retomar'), findsNothing);
    });

    testWidgets('has no folder, and another one is chosen where it may be', (tester) async {
      var chosen = 0;
      await shows(tester, NoFolder(bot: nuno, path: const FolderPath('Projetos/cartazes'), onChoose: () => chosen++));
      sees(
        tester,
        'Nuno está sem pasta. A pasta Projetos › cartazes foi apagada, movida ou mudou de nome no computador.',
      );
      await tester.tap(button('Escolher outra pasta'));
      expect(chosen, 1);
      await shows(tester, NoFolder(bot: nuno, path: null, onChoose: null));
      sees(tester, 'A pasta foi apagada');
      expect(button('Escolher outra pasta'), findsNothing);
    });

    testWidgets('gave no sign, and the steps are in order', (tester) async {
      await shows(tester, Silent(nuno), textScale: 2);
      sees(tester, 'Nuno ainda não respondeu.');
      sees(tester, '2. Se ele pedir, entre na sua conta. 3. Volte aqui e escreva de novo para Nuno.');
      expect(tester.takeException(), isNull);
    });
  });
}
