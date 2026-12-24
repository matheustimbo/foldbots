import 'package:app/routes/history_memory.dart';
import 'package:app/routes/route.dart';
import 'package:app/screens/new_bot/bot_fields.dart';
import 'package:app/store/select.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../app_kit.dart';
import 'bots_kit.dart';

/// The folder of a bot, chosen among the owner's: `folder` of `new-bot.test.tsx`.
void main() {
  setUpAll(loadFonts);
  const written = 'Escreva o caminho ou escolha abaixo';
  final moves = EditBotRoute(EditPart.folder, botNamed('Íris'));

  Future<(Served, MemoryHistory)> open(
    WidgetTester tester, {
    AppRoute at = FixedRoute.botFolder,
    ClientState? state,
    Map<String, List<FolderEntry>>? folders,
    void Function(Served served)? first,
    Size size = phone,
    double textScale = 1,
  }) async {
    final served = Served(state ?? oficina(), folders: folders);
    first?.call(served);
    final history = await showApp(tester, client: served.client, size: size, at: at.hash, textScale: textScale);
    await settle(tester, served);
    return (served, history);
  }

  Future<void> writes(WidgetTester tester, Served served, String path) async {
    await tester.write(written, path);
    await tester.pump(const Duration(milliseconds: 450));
    await settle(tester, served);
  }

  FolderPick? picked(Served served) => served.client.state.draft!.folder;

  testWidgets("is found by going through the owner's, and the page says what working there means", (tester) async {
    final (served, history) = await open(tester, at: FixedRoute.newBot);
    await tester.does(button(RegExp('^Pasta')), served);
    sees(tester, 'Sua pasta pessoal');
    sees(tester, 'Não aparecem: pastas ocultas, de programas e as que outras pessoas podem mudar.');
    sees(tester, 'Abra uma pasta para começar.');
    await tester.does(button('Projetos'), served);
    sees(tester, 'Abra a pasta em que o bot vai trabalhar.');
    await tester.does(button('loja'), served);
    expect(writtenIn(tester, written), 'Projetos/loja');
    sees(tester, 'Não há outras pastas aqui dentro.');
    await tester.does(button('Usar “loja”'), served);
    expect(history.hash, FixedRoute.newBot.hash);
    expect(picked(served), const PlacePick(FolderPath('Projetos/loja'), isNew: false, git: true));
    expect(isFocused(tester, button(RegExp('^Pasta'))), isTrue);
    sees(
      tester,
      'O bot vai mexer direto nos arquivos desta pasta. O que ele mudar ou apagar não volta sozinho. Guarde uma cópia.',
    );
    sees(tester, 'Esta pasta é um projeto com git. Antes de usar o git nela, veja o que o bot mudou.');
    await tester.does(button('Usar uma pasta nova'), served);
    seesNot(tester, 'O bot vai mexer direto nos arquivos desta pasta.');
  });

  testWidgets('of another bot is locked, and one that holds such a folder cannot be used', (tester) async {
    final (served, _) = await open(tester);
    await tester.does(button('Projetos'), served);
    expect(isOff(tester, RegExp('^convites')), isTrue);
    sees(tester, 'convites Íris trabalha aqui');
    await tester.does(button(RegExp('^convites')), served);
    sees(tester, 'Íris já trabalha nesta pasta.');
    expect(writtenIn(tester, written), 'Projetos');
    await tester.hushed();
    await tester.does(button('Subir para sua pasta pessoal'), served);
    await tester.does(button('Documentos'), served);
    sees(tester, 'Inverno Um bot trabalha aqui dentro');
    await tester.does(button(RegExp('^Inverno')), served);
    sees(tester, 'Um bot já trabalha aqui dentro. Escolha outra pasta.');
    expect(button(RegExp('^Usar')), findsNothing);
    expect(button('Subir para Documentos'), findsOneWidget);
  });

  for (final (problem, says) in [
    (null, 'Essa pasta não serve para um bot. Escolha outra.'),
    (FolderProblemKnown.cannotWork, 'Um bot não pode começar nesta pasta agora. Escolha outra.'),
    (FolderProblemKnown.notAllowed, 'Um bot não pode trabalhar nesta pasta. Escolha outra.'),
  ]) {
    testWidgets('that the service does not open says no more than it did: ${problem?.name}', (tester) async {
      final (served, _) = await open(tester);
      served.refused['Projetos/loja'] = CommandRejected(
        reason: CommandRejectionKnown.folderRefused,
        folderProblem: problem,
      );
      await tester.does(button('Projetos'), served);
      await tester.does(button('loja'), served);
      sees(tester, says);
      sees(tester, 'Abra uma das pastas acima.');
      expect(button(RegExp('^Usar')), findsNothing);
    });
  }

  testWidgets('that is written and does not exist can be made', (tester) async {
    final (served, _) = await open(tester);
    await writes(tester, served, 'Projetos/cartazes-2027');
    sees(tester, 'Esta pasta não existe no computador.');
    sees(tester, 'Crie esta pasta ou abra outra.');
    await tester.does(button('Criar “cartazes-2027”'), served);
    sees(tester, 'Esta pasta ainda não existe. Ela será criada junto com o bot.');
    await tester.does(button('Usar “cartazes-2027”'), served);
    expect(picked(served), const PlacePick(FolderPath('Projetos/cartazes-2027'), isNew: true));
  });

  testWidgets('is looked for once the owner stops writing, or at Enter', (tester) async {
    final (served, _) = await open(tester);
    await tester.write(written, 'Projetos');
    await tester.pump(const Duration(milliseconds: 400));
    sees(tester, 'Sua pasta pessoal');
    await tester.pump(const Duration(milliseconds: 60));
    await settle(tester, served);
    seesNot(tester, 'Sua pasta pessoal');
    await tester.showKeyboard(field(written));
    await tester.write(written, 'Documentos');
    await tester.enter();
    await settle(tester, served);
    expect(button('Contratos'), findsOneWidget);
  });

  testWidgets('is named where the owner is, and a name that cannot be says why', (tester) async {
    final (served, _) = await open(tester);
    await tester.does(button('Projetos'), served);
    for (final (name, says) in [
      ('', 'Escreva o nome da pasta.'),
      ('.escondida', 'O nome não pode começar com ponto.'),
      ('Cartazes', 'Já existe uma pasta com esse nome.'),
      ('a/b', 'Uma pasta não pode ter esse nome.'),
    ]) {
      if (button('Criar uma pasta aqui').evaluate().isNotEmpty) {
        await tester.does(button('Criar uma pasta aqui'), served);
        expect(isFocused(tester, field('Nome da pasta nova')), isTrue);
      }
      await tester.write('Nome da pasta nova', name);
      await tester.does(button('Criar'), served);
      sees(tester, says);
      await tester.hushed();
    }
    await tester.write('Nome da pasta nova', 'panfletos');
    await tester.enter();
    await settle(tester, served);
    sees(tester, 'Esta pasta ainda não existe. Ela será criada junto com o bot.');
    expect(writtenIn(tester, written), 'Projetos/panfletos');
    // Going up and down again finds it still.
    await tester.does(button('Subir para Projetos'), served);
    await writes(tester, served, 'Projetos/panfletos');
    expect(button('Usar “panfletos”'), findsOneWidget);
  });

  testWidgets('cannot be chosen while the computer does not answer, and is asked for again', (tester) async {
    final (served, _) = await open(
      tester,
      first: (served) => served.refused[''] = const CommandRejected(reason: CommandRejectionKnown.computerUnreachable),
    );
    sees(tester, 'O computador não respondeu.');
    expect(field(written), findsNothing);
    served.refused.clear();
    await tester.does(button('Tentar de novo'), served);
    expect(button('Projetos'), findsOneWidget);
  });

  testWidgets('that exists is not offered by a service that has no such ability', (tester) async {
    await open(tester, state: oficina(abilities: makesOnly));
    sees(tester, 'Novo bot');
    expect(button(RegExp('^Pasta')), findsNothing);
    sees(tester, 'Uma pasta nova');
  });

  testWidgets('that exists is no place to move to, for a service that only makes new ones', (tester) async {
    const abilities = {AbilityKnown.makeBots, AbilityKnown.editBots, AbilityKnown.changeFolder};
    final (served, _) = await open(
      tester,
      at: moves,
      state: oficina(abilities: abilities),
    );
    await writes(tester, served, 'Projetos/cartazes');
    expect(writtenIn(tester, written), 'Projetos/cartazes');
    expect(button(RegExp('^Usar')), findsNothing);
    await writes(tester, served, 'Projetos/pinturas');
    await tester.does(button('Criar “pinturas”'), served);
    expect(button('Usar “pinturas”'), findsOneWidget);
  });

  testWidgets('that is written is a path, and the device corrects no word of it', (tester) async {
    await open(tester);
    final EditableText(:autocorrect, :enableSuggestions) = tester.widget(field(written));
    expect((autocorrect, enableSuggestions), (false, false));
  });

  testWidgets('is read no more once the page that asked for it twice is gone', (tester) async {
    final served = Served(oficina());
    const path = FolderPath('Projetos');
    Widget page({required bool reads}) => ClientScope(
      client: served.client,
      child: reads ? const ReadsFolders(paths: [path, path], child: SizedBox()) : const SizedBox(),
    );
    await tester.pumpWidget(page(reads: true));
    await tester.pump();
    while (served.answer()) {}
    await tester.pumpWidget(page(reads: false));
    final before = served.client.commandsOf<ReadFolders>().length;
    served.client.forgetFolders();
    expect(before, 1);
    expect(served.client.commandsOf<ReadFolders>(), hasLength(before));
  });

  testWidgets('of a bot that moves is looked for beside the one it is in, which is marked', (tester) async {
    final (served, history) = await open(tester, at: moves);
    sees(tester, 'convites A pasta de agora');
    await tester.does(button(RegExp('^convites')), served);
    await tester.hushed();
    await tester.does(button('cartazes'), served);
    await tester.does(button('Usar “cartazes”'), served);
    expect(served.client.state.edit!.changes.folder, const PlacePick(FolderPath('Projetos/cartazes'), isNew: false));
    expect(history.hash, moves.at(EditPart.all).hash);
    expect(isOpen(tester, RegExp('^Pasta no computador')), isTrue);
    expect(isFocused(tester, button(RegExp('^Pasta no computador'))), isTrue);
  });

  testWidgets('Escape goes back to the page of the bot', (tester) async {
    final (_, history) = await open(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(history.hash, FixedRoute.newBot.hash);
  });

  testWidgets('an event that the page does not show builds nothing of it again', (tester) async {
    final (served, _) = await open(tester);
    final page = find.byKey(const ValueKey('the folder of a bot'));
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
      final (served, _) = await open(tester, size: size, textScale: scale);
      expect(tester.takeException(), isNull);
      await tester.does(button('Projetos'), served);
      await tester.does(button('Criar uma pasta aqui'), served);
      expect(tester.takeException(), isNull);
      await tester.does(button('cartazes'), served);
      expect(button('Usar “cartazes”'), findsOneWidget);
      expect(tester.takeException(), isNull);
    });
  }
}
