import 'package:app/routes/history_memory.dart';
import 'package:app/routes/route.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldies_flutter/foldies_flutter.dart' show Foldie;

import '../app_kit.dart';
import 'bots_kit.dart';

/// Making a bot, as the owner does it: `new-bot.test.tsx`.
void main() {
  setUpAll(loadFonts);
  final newBot = FixedRoute.newBot.hash;

  Future<(Served, MemoryHistory)> open(
    WidgetTester tester, {
    ClientState? state,
    String? at,
    bool moves = false,
    Size size = phone,
    double textScale = 1,
  }) async {
    final served = Served(state ?? oficina());
    final history = await showApp(
      tester,
      client: served.client,
      size: size,
      moves: moves,
      at: at ?? newBot,
      textScale: textScale,
    );
    await settle(tester, served);
    return (served, history);
  }

  Future<void> fill(WidgetTester tester, String name, String job) async {
    await tester.write('Nome', name);
    await tester.write('Função', job);
  }

  for (final face in [true, false]) {
    testWidgets('guards creation on return from the ${face ? "face" : "folder"}', (tester) async {
      final (served, _) = await open(tester, moves: face);
      await fill(tester, 'Nuno', 'Cartazes');
      if (face) {
        await tester.does(button('Mudar o rosto'));
        await tester.does(button('Pronto'));
      } else {
        await tester.does(button(RegExp('^Pasta')), served);
        await tester.does(button('Projetos'), served);
        await tester.does(button('loja'), served);
        await tester.does(button('Usar “loja”'), served);
      }
      await tester.does(button('Criar bot'));
      expect(served.client.state.making, isNull);
      final held = await tester.startGesture(tester.getCenter(button('Criar bot')));
      await tester.pump(const Duration(seconds: 1));
      await held.up();
      await tester.pump();
      expect(served.client.state.making, isNull);
      await tester.tap(button('Criar bot'));
      await tester.pump();
      expect(served.client.state.making, isNotNull);
      served.makes();
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pump(const Duration(seconds: 5));
    });
  }

  group('the first bot of all', () {
    testWidgets('is made one question at a time', (tester) async {
      final (served, history) = await open(tester, state: nobody());
      sees(tester, 'Que rosto o bot vai ter?');
      sees(tester, 'Depois: o nome, a função e a pasta.');
      await tester.does(button('Continuar'));
      sees(tester, 'Que nome o bot vai ter?');
      await tester.does(button('Continuar'));
      sees(tester, 'Escolha uma ideia ou escreva um nome.');
      await tester.does(button('Nuno'));
      seesNot(tester, 'Escolha uma ideia ou escreva um nome.');
      await tester.does(button('Continuar'));
      sees(tester, 'O que Nuno vai fazer?');
      await tester.does(button('Textos'));
      sees(tester, 'Escreve, revisa e resume.');
      await tester.showKeyboard(field(RegExp('^O que Nuno vai fazer')));
      await tester.enter();
      await settle(tester, served);
      sees(tester, 'Onde Nuno vai trabalhar?');
      sees(tester, 'FoldBots › textos');
      await tester.does(button('Continuar'));
      sees(tester, 'Nuno já pode começar.');
      await tester.does(button('Criar Nuno'));
      final asked = served.client.commandsOf<MakeBot>().single;
      expect(
        (asked.name, asked.job, asked.role, asked.strength, asked.acts, asked.publishes),
        (
          'Nuno',
          'Textos',
          'Escreve, revisa e resume.',
          StrengthKnown.strongest,
          ActsKnown.directly,
          PublishesKnown.asksToSend,
        ),
      );
      expect((asked.folder as FreshFolder).name, const NewFolderName('textos'));
      served.makes();
      await tester.pumpAndSettle();
      expect(history.hash, '#/c/talk-made');
      expect(served.client.state.making, isNull);
    });

    testWidgets('goes back to a question that was answered, and then on to the first that was not', (tester) async {
      await open(tester, state: nobody());
      await tester.does(button('Continuar'));
      await tester.does(button('Mel'));
      await tester.does(button('Continuar'));
      await tester.does(button(RegExp('^Rosto Menta, curioso')));
      sees(tester, 'Este é o rosto de Mel.');
      await tester.does(button('Continuar'));
      sees(tester, 'O que Mel vai fazer?');
    });

    testWidgets('opens the question that the service refused', (tester) async {
      final (served, _) = await open(tester, state: nobody());
      served.client.changeDraft(
        (d, _) => d.copyWith(
          name: 'Nuno',
          job: 'Textos',
          answered: {MakeStep.look, MakeStep.name, MakeStep.job, MakeStep.folder},
          at: MakeStep.rest,
        ),
      );
      await tester.pumpAndSettle();
      await tester.does(button('Criar Nuno'));
      served.refuse<MakeBot>(CommandRejectionKnown.folderRefused, problem: FolderProblemKnown.exists);
      await settle(tester, served);
      sees(tester, 'Onde Nuno vai trabalhar?');
      sees(tester, 'Já existe uma pasta com esse nome.');
    });

    testWidgets('opens the question of a name that another device took since', (tester) async {
      final (served, _) = await open(tester, state: nobody());
      served.client.changeDraft(
        (d, _) => d.copyWith(name: 'Nuno', job: 'Textos', answered: {...MakeStep.values}, at: MakeStep.rest),
      );
      served.client.change((s) => s.copyWith(bots: [bot('Nuno')]));
      await tester.pumpAndSettle();
      await tester.does(button('Criar Nuno'));
      sees(tester, 'Já existe um bot chamado Nuno.');
      expect(served.client.commandsOf<MakeBot>(), isEmpty);
    });

    testWidgets('gives the focus back to the button that opened the page of the face', (tester) async {
      final (_, history) = await open(tester, state: nobody());
      await tester.does(button('Olhos e temperamento'));
      expect(history.hash, FixedRoute.botFace.hash);
      await tester.does(button('Pronto'));
      expect(isFocused(tester, button('Olhos e temperamento')), isTrue);
      await tester.hushed();
    });

    testWidgets('keeps the bot face in sight while the look step scrolls on a low screen', (tester) async {
      await open(tester, state: nobody(), size: const Size(390, 600));
      final preview = find.byType(Foldie).first;
      final top = tester.getTopLeft(preview).dy;
      expect(top, greaterThan(0));
      await tester.ensureVisible(button('Continuar'));
      await tester.pumpAndSettle();
      expect(tester.getTopLeft(preview).dy, moreOrLessEquals(top, epsilon: 1));
    });

    testWidgets('waits, filled in, for the owner to come back', (tester) async {
      final (served, history) = await open(tester, state: nobody());
      await tester.does(button('Continuar'));
      await tester.does(button('Nuno'));
      await tester.does(button('Continuar'));
      await tester.does(button('Voltar'));
      expect(history.hash, '#/');
      sees(tester, 'O que você preencheu ficou guardado.');
      expect(served.client.state.draft?.name, 'Nuno');
      await tester.hushed();
      await tester.go(FixedRoute.newBot);
      sees(tester, 'Continuando de onde você parou.');
      sees(tester, 'O que Nuno vai fazer?');
      await tester.hushed();
    });
  });

  group('the next bot', () {
    testWidgets('needs a name and what it does, and opens its conversation', (tester) async {
      final (served, history) = await open(tester);
      sees(tester, 'Faltam o nome e a função.');
      await tester.does(button('Criar bot'));
      sees(tester, 'Escreva um nome.');
      sees(tester, 'Escreva a função em uma ou duas palavras.');
      expect(isFocused(tester, field('Nome')), isTrue);
      await fill(tester, 'Nuno', 'Cartazes');
      seesNot(tester, 'Escreva um nome.');
      await tester.does(button('Criar bot'));
      expect(served.client.commandsOf<MakeBot>().single.role, isNull);
      served.makes();
      await tester.pumpAndSettle();
      expect(history.hash, '#/c/talk-made');
    });

    testWidgets('gives the focus back to what opened the page of the face, or of the folder', (tester) async {
      final (served, _) = await open(tester);
      for (final from in [button('Mudar o rosto'), button(RegExp('^Pasta'))]) {
        await tester.does(from, served);
        await tester.does(button('Voltar'));
        expect(isFocused(tester, from), isTrue);
      }
    });

    testWidgets('that takes one of the ideas is for what the idea says', (tester) async {
      final (served, _) = await open(tester);
      await fill(tester, 'Nuno', 'textos');
      await tester.does(button('Criar bot'));
      expect(served.client.commandsOf<MakeBot>().single.role, 'Escreve, revisa e resume.');
    });

    testWidgets('comes in the order the owner approved: its face, its name, what it does, its folder', (tester) async {
      await open(tester);
      final tops = [
        for (final each in [button('Mudar o rosto'), field('Nome'), field('Função'), button(RegExp('^Pasta'))])
          tester.getTopLeft(each).dy,
      ];
      expect(tops, [...tops]..sort());
      sees(tester, 'Uma pasta nova');
    });

    testWidgets(
      'says at the folder that the computer refused it, and offers to make the bot, not to try the same again',
      (tester) async {
        final (served, _) = await open(tester);
        await fill(tester, 'Nuno', 'Cartazes');
        await tester.does(button('Criar bot'));
        served.refuse<MakeBot>(CommandRejectionKnown.folderRefused, problem: FolderProblemKnown.othersCanWrite);
        await settle(tester, served);
        sees(tester, 'Outras pessoas deste computador podem mudar esta pasta. Escolha outra.');
        expect(button('Criar bot'), findsOneWidget);
        expect(button('Tentar de novo'), findsNothing);
        expect(isFocused(tester, button(RegExp('^Pasta'))), isTrue);
      },
    );

    testWidgets('says who has the name before it asks the service', (tester) async {
      final (served, _) = await open(tester);
      await fill(tester, 'vega', 'Cartazes');
      await tester.does(button('Criar bot'));
      sees(tester, 'Já existe um bot chamado Vega. Escolha outro nome.');
      expect(served.client.commandsOf<MakeBot>(), isEmpty);
    });

    testWidgets('shows that it is being made, fixed as it was asked for, wherever the owner goes', (tester) async {
      final (served, history) = await open(tester);
      await fill(tester, 'Nuno', 'Cartazes');
      await tester.does(button('Criar bot'));
      expect(isOff(tester, 'Criando'), isTrue);
      expect(tester.widget<EditableText>(field('Nome')).readOnly, isTrue);
      await tester.does(button('Mudar o rosto'));
      expect(history.hash, newBot);
      await tester.go(FixedRoute.botFace);
      expect(button('Criando'), findsOneWidget, reason: 'an address does not lead away from it');
      // From the address of the face to that of the page, and from there home.
      await tester.does(button('Voltar'));
      await tester.does(button('Voltar'));
      served.makes();
      await tester.pumpAndSettle();
      expect(history.hash, '#/');
      expect(served.client.state.making, isNull);
    });

    for (final (reason, says) in [
      (
        CommandRejectionKnown.computerFull,
        'Feche programas no computador ou remova um bot que você não usa. Depois, tente de novo.',
      ),
      (
        CommandRejectionKnown.computerUnreachable,
        'O bot não foi criado. O que você preencheu continua aqui. Veja se o computador está ligado e tente de novo.',
      ),
      (CommandRejectionKnown.tooMany, 'Remova um que você não usa mais para dar lugar a outro.'),
      (CommandRejectionKnown.notOffered, 'Este serviço não cria mais um bot assim.'),
      (CommandRejectionKnown.notFound, 'O espaço deste bot não existe mais.'),
      (CommandRejectionKnown.loginMayNotPublish, 'O bot não foi criado, e o que você preencheu continua aqui.'),
      (CommandRejectionKnown.invalid, 'O bot não foi criado, e o que você preencheu continua aqui.'),
    ]) {
      testWidgets('refused with ${reason.name} keeps what was filled in, and says what to do', (tester) async {
        final (served, _) = await open(tester);
        await fill(tester, 'Nuno', 'Cartazes');
        await tester.does(button('Criar bot'));
        served.refuse<MakeBot>(reason);
        await tester.pumpAndSettle();
        sees(tester, says);
        expect(writtenIn(tester, 'Nome'), 'Nuno');
        expect(button('Tentar de novo'), findsOneWidget);
      });
    }

    for (final (reason, says) in [
      (CommandRejectionKnown.computerFull, 'O computador não aguenta mais um bot agora.'),
      (CommandRejectionKnown.tooMany, 'Não há lugar para mais um bot.'),
    ]) {
      testWidgets('refused with ${reason.name}, sends nobody to remove a bot where none can be removed', (
        tester,
      ) async {
        final (served, _) = await open(tester, state: oficina(abilities: makesOnly));
        await fill(tester, 'Nuno', 'Cartazes');
        await tester.does(button('Criar bot'));
        served.refuse<MakeBot>(reason);
        await tester.pumpAndSettle();
        sees(tester, says);
        expect(onScreen(tester), isNot(matches(RegExp('[Rr]emova'))));
      });
    }

    testWidgets('shows what this service does not offer as locked', (tester) async {
      await open(tester, state: oficina(abilities: makesOnly));
      await tester.does(button(RegExp('^Como trabalha')));
      await tester.does(button(RegExp('^Como age')));
      sees(tester, 'Ainda não dá para escolher: o app ainda não mostra os pedidos deste bot.');
      await tester.does(find.text('Pergunta antes'));
      sees(tester, 'Opus 5.6, age direto, pergunta só para enviar');
      await tester.does(button(RegExp('^Para publicar')));
      sees(tester, 'Não dá para escolher: este bot usa o seu acesso ao Claude');
      await tester.does(find.text('Pergunta sempre'));
      sees(tester, 'Opus 5.6, age direto, pergunta sempre');
    });

    testWidgets('offers every way of working when the service does', (tester) async {
      await open(tester);
      await tester.does(button(RegExp('^Como trabalha')));
      await tester.does(button(RegExp('^Como age')));
      await tester.does(find.text('Pergunta antes'));
      sees(tester, 'Opus 5.6, pergunta antes, pergunta só para enviar');
    });

    testWidgets("has no place left at the contract's most", (tester) async {
      final (_, history) = await open(tester, state: oficina(bots: [for (var i = 0; i < 50; i++) bot('Bot $i')]));
      sees(tester, 'Já são 50 bots, o máximo.');
      await tester.does(button('Ver os bots'));
      expect(history.hash, '#/');
    });

    testWidgets('is not on a service that makes none: the address leads home', (tester) async {
      await open(tester, state: oficina(abilities: const {}));
      expect(find.byKey(const ValueKey('making a bot')), findsNothing);
      sees(tester, 'Vega');
    });

    testWidgets('draws another face, and keeps how it moves', (tester) async {
      final (served, _) = await open(tester);
      final before = served.client.state.draft!.look;
      await tester.does(button('Sortear'));
      final look = served.client.state.draft!.look;
      expect(look, isNot(same(before)));
      expect(look.temperament, before.temperament);
    });

    testWidgets('has room for no more than the contract takes, and says when that is near', (tester) async {
      final (served, _) = await open(tester);
      await tester.write('Função', '🎨' * 30);
      expect(codePoints(served.client.state.draft!.job), jobMax);
      sees(tester, '24 de 24');
    });

    testWidgets('is made with Enter in its last field', (tester) async {
      final (served, _) = await open(tester);
      await tester.write('Nome', 'Nuno');
      await tester.enter();
      expect(isFocused(tester, field('Função')), isTrue);
      await tester.write('Função', 'Textos');
      await tester.enter();
      expect(served.client.commandsOf<MakeBot>(), hasLength(1));
    });

    testWidgets('that works in a folder of the owner says that the other devices will show it', (tester) async {
      final (served, _) = await open(tester, state: oficina(devices: 2));
      served.client.changeDraft(
        (d, _) => d.copyWith(
          name: 'Nuno',
          job: 'Loja',
          folder: (const PlacePick(FolderPath('Projetos/loja'), isNew: false, git: true),),
        ),
      );
      await tester.pumpAndSettle();
      sees(tester, 'Esta pasta é um projeto com git. Antes de usar o git nela, veja o que o bot mudou.');
      await tester.does(button('Criar bot'));
      served.makes(folder: 'Projetos/loja');
      await tester.pump();
      await tester.pump();
      sees(tester, 'Seus outros aparelhos vão mostrar um aviso sobre esta pasta.');
      await tester.hushed();
    });
  });

  for (final (reason, abilities, says) in [
    ('that lets the owner choose one', null, 'Um bot não pode começar nesta pasta agora. Escolha outra.'),
    (
      'that only makes new ones',
      makesOnly,
      'Um bot não pode começar nesta pasta agora. Com outra função, a pasta é outra.',
    ),
  ]) {
    testWidgets('a refusal of the folder is read aloud and stands by it, with a service $reason', (tester) async {
      final (served, _) = await open(tester, state: oficina(abilities: abilities));
      await fill(tester, 'Nuno', 'Textos');
      await tester.does(button('Criar bot'));
      served.refuse<MakeBot>(CommandRejectionKnown.folderRefused, problem: FolderProblemKnown.cannotWork);
      await settle(tester, served);
      sees(tester, says);
      final semantics = tester.getSemantics(find.text(says));
      expect(semantics.flagsCollection.isLiveRegion, isTrue);
    });
  }

  testWidgets('Escape goes back, and so does the back of the device', (tester) async {
    final (_, history) = await open(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(history.hash, '#/');
    await tester.go(FixedRoute.newBot);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(history.hash, '#/');
  });

  testWidgets('an event that the page does not show builds nothing of it again', (tester) async {
    final (served, _) = await open(tester);
    final page = find.byKey(const ValueKey('making a bot'));
    for (final event in <ClientState Function(ClientState)>[
      (s) => s.copyWith(spaceFull: (false,)),
      (s) => doing(s, 'Vega', BotActivityKnown.working),
      (s) => hears(s, talkWith('Vega'), said('chegou')),
    ]) {
      final rebuilt = await rebuiltBy(tester, () => served.client.change(event));
      expect(rebuilt.length, outside(rebuilt, page).length);
    }
  });

  for (final (size, scale) in [(phone, 1.0), (phone, 2.0), (halves, 1.0), (side, 1.0), (side, 2.0), (three, 1.0)]) {
    testWidgets('both pages fit at ${size.width.round()} with the text at $scale', (tester) async {
      await open(tester, size: size, textScale: scale);
      await fill(tester, 'Bartolomeu Montenegro Cavalcanti', 'Acompanhamento de prazos');
      await tester.does(button(RegExp('^Como trabalha')));
      await tester.does(button(RegExp('^Modelo')));
      expect(tester.takeException(), isNull);
      // Another app, and not the same one with another client.
      await tester.pumpWidget(const SizedBox());
      await open(tester, state: nobody(), size: size, textScale: scale);
      for (var i = 0; i < 5; i++) {
        expect(tester.takeException(), isNull);
        if (button('Continuar').evaluate().isEmpty) break;
        if (button('Nuno').evaluate().isNotEmpty) await tester.does(button('Nuno'));
        if (button('Textos').evaluate().isNotEmpty) await tester.does(button('Textos'));
        await tester.does(button('Continuar'));
      }
      sees(tester, 'Nuno já pode começar.');
      expect(tester.takeException(), isNull);
    });
  }
}
