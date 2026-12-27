import 'package:app/routes/history_memory.dart';
import 'package:app/routes/route.dart';
import 'package:app/screens/edit_bot/bot_pages.dart';
import 'package:app/ui/icon.dart';
import 'package:app/ui/line_field.dart';
import 'package:app/ui/press.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../app_kit.dart';
import 'bots_kit.dart';

/// A bot as its owner changes it, pauses it and removes it: `edit-bot.test.tsx` and `edit-bot-rules.test.tsx`.
void main() {
  setUpAll(loadFonts);
  final iris = botNamed('Íris');
  final page = EditBotRoute(EditPart.all, iris);
  final folderRow = RegExp('^Pasta no computador');
  final modelRow = RegExp('^Modelo');
  const fromTalk = 'Função';
  const newJob = 'Avisos';

  Future<(Served, MemoryHistory)> open(
    WidgetTester tester, {
    AppRoute? at,
    ClientState? state,
    Size size = phone,
    double textScale = 1,
    void Function(Served served)? first,
    TestDevice? device,
  }) async {
    final served = Served(state ?? oficina());
    first?.call(served);
    final history = await showApp(
      tester,
      client: served.client,
      size: size,
      at: (at ?? page).hash,
      textScale: textScale,
      device: device,
    );
    await settle(tester, served);
    return (served, history);
  }

  bool isLock(Widget widget) => widget is PicIcon && widget.pic == Pic.lock;
  List<EditBot> asked(Served served) => served.client.commandsOf<EditBot>();

  /// "Descartar" was not there a moment ago, and a press on it does nothing at first.
  Future<void> rename(WidgetTester tester) async {
    await tester.write(fromTalk, newJob);
    await tester.armed();
  }

  /// Another folder is chosen, on its own page.
  Future<void> moves(WidgetTester tester, Served served, {bool wait = true}) async {
    if (!isOpen(tester, folderRow)) await tester.does(button(folderRow), served);
    await tester.does(button('Trocar a pasta'), served);
    await tester.does(button('cartazes'), served);
    await tester.does(button('Usar “cartazes”'), served);
    if (wait) await tester.pump(const Duration(seconds: 1));
  }

  Future<void> faster(WidgetTester tester) async {
    await tester.does(button(modelRow));
    await tester.does(button(RegExp(r'^Sonnet 5\.6')));
  }

  group('the page that edits a bot', () {
    testWidgets('stays over the keyboard of a phone, whose round corners show the page', (tester) async {
      const keyboard = 336.0;
      await open(tester);
      await rename(tester);
      tester.view.viewInsets = FakeViewPadding(bottom: keyboard * tester.view.devicePixelRatio);
      addTearDown(tester.view.resetViewInsets);
      await tester.pumpAndSettle();
      expect(tester.getRect(button('Descartar')).bottom, lessThanOrEqualTo(phone.height - keyboard));
      expect(tester.getRect(field(fromTalk)).bottom, lessThan(tester.getRect(button('Salvar')).top));

      final layer = tester.binding.renderViews.single.debugLayer! as OffsetLayer;
      final bytes = await tester.runAsync(() async {
        final image = await layer.toImage(Offset.zero & phone);
        final data = await image.toByteData();
        image.dispose();
        return data!;
      });
      int at(double y) => bytes!.getUint32(((y * phone.width) + 2).toInt() * 4);
      expect(at(phone.height - keyboard + 1), at(phone.height - keyboard - 1));
    });

    testWidgets('saves only what changed, and goes back', (tester) async {
      final (served, history) = await open(tester, at: EditBotRoute(EditPart.all, iris, back: talkWith('Íris')));
      sees(tester, 'Editar Alertas');
      expect(button('Salvar'), findsNothing);
      expect(button('Descartar'), findsNothing);
      await rename(tester);
      await tester.does(button('Salvar'));
      expect(isOff(tester, 'Salvando'), isTrue);
      expect(tester.widget<LineField>(find.byType(LineField).first).fixed, isTrue);
      served.saves();
      await tester.pumpAndSettle();
      sees(tester, 'Salvo.');
      final EditBot(:job, :name, :look, :folder, :strength, :acts, :publishes) = asked(served).single;
      expect((job, name, look, folder, strength, acts, publishes), (newJob, null, null, null, null, null, null));
      expect(history.hash, TalkRoute(talkWith('Íris')).hash);
      await tester.hushed();
    });

    testWidgets('goes back to what the bot is with Descartar, which asks before it drops what was typed', (
      tester,
    ) async {
      final (served, _) = await open(tester);
      await rename(tester);
      await tester.does(button('Descartar'));
      expect(writtenIn(tester, 'Função'), newJob);
      await tester.armed();
      await tester.does(button('Confirmar: descartar'));
      sees(tester, 'Voltou ao que era.');
      expect(writtenIn(tester, 'Função'), 'Alertas');
      expect(button('Salvar'), findsNothing);
      expect(asked(served), isEmpty);
      await tester.hushed();
    });

    testWidgets('takes back at one press what was only chosen', (tester) async {
      await open(tester);
      await faster(tester);
      // A press on what was not there a moment ago does nothing.
      await tester.armed();
      await tester.does(button('Descartar'));
      sees(tester, 'Voltou ao que era.');
      expect(button('Salvar'), findsNothing);
      await tester.hushed();
    });

    testWidgets('does not drop what was typed after the page was last drawn', (tester) async {
      final (served, _) = await open(tester);
      await faster(tester);
      await tester.armed();
      served.client.changeEdit((_, _) => const BotChanges(job: newJob));
      await tester.tap(button('Descartar'));
      await tester.pumpAndSettle();
      expect(writtenIn(tester, 'Função'), newJob);
    });

    testWidgets('keeps the focus in the button that saves, while it does and after a refusal', (tester) async {
      final (served, _) = await open(tester);
      await rename(tester);
      await tester.entersOn(button('Salvar'));
      expect(isFocused(tester, button('Salvando')), isTrue);
      hearsBusy('Salvando');
      served.refuse<EditBot>(CommandRejectionKnown.computerUnreachable);
      await tester.pumpAndSettle();
      expect(isFocused(tester, button('Tentar de novo')), isTrue);
    });

    testWidgets('has the browser ask before it leaves, wherever the owner is, only while there are changes', (
      tester,
    ) async {
      final device = TestDevice();
      final (served, _) = await open(tester, device: device);
      expect(device.holds, isFalse);
      await rename(tester);
      expect(device.holds, isTrue);
      await tester.does(button('Descartar'));
      await tester.armed();
      await tester.does(button('Confirmar: descartar'));
      expect(device.holds, isFalse);
      await rename(tester);
      expect(device.holds, isTrue);
      // The device is shut out, and nothing of the space is left to lose.
      served.client.put(
        const ClientState(
          entry: EntryBarred(BarredByService(EntryRefusalKnown.deviceRemoved), lostText: true, others: null),
        ),
      );
      await tester.pump();
      expect(device.holds, isFalse);
    });

    testWidgets('asks again about Descartar when more was typed since', (tester) async {
      await open(tester);
      await rename(tester);
      await tester.does(button('Descartar'));
      await tester.armed();
      await tester.write('Função', '$newJob!');
      await tester.pumpAndSettle();
      expect(button('Confirmar: descartar'), findsNothing);
      await tester.does(button('Descartar'));
      expect(writtenIn(tester, 'Função'), '$newJob!');
    });

    testWidgets('works for another bot while the first one is being saved, and says Salvando on that one', (
      tester,
    ) async {
      final (served, _) = await open(tester);
      await rename(tester);
      await tester.does(button('Salvar'));
      await tester.go(EditBotRoute(EditPart.all, botNamed('Vega')));
      sees(tester, 'Editar Fotos');
      await tester.write('Função', 'Retratos');
      await tester.pumpAndSettle();
      expect(button('Salvar'), findsOneWidget);
      await tester.write('Função', 'Fotos');
      await tester.go(page);
      expect(isOff(tester, 'Salvando'), isTrue);
      expect(writtenIn(tester, 'Função'), newJob);
      served.saves();
      await tester.pumpAndSettle();
      sees(tester, 'Salvo.');
      await tester.hushed();
    });

    testWidgets('starts from what the bot is after it was left without saving', (tester) async {
      final (served, history) = await open(tester);
      await rename(tester);
      await tester.does(button('Voltar'));
      expect(history.hash, page.hash);
      await tester.pump(const Duration(milliseconds: 1100));
      await tester.does(button('Sair sem salvar'));
      expect(history.hash, '#/');
      sees(tester, 'Nada mudou em Íris.');
      expect(asked(served), isEmpty);
      await tester.hushed();
      await tester.go(page);
      expect(writtenIn(tester, 'Função'), 'Alertas');
      await tester.does(button('Voltar'));
      seesNot(tester, 'Nada mudou em Íris.');
    });

    testWidgets('changes the face on its own page', (tester) async {
      final (served, _) = await open(tester);
      await tester.does(button('Mudar o rosto'));
      await tester.does(button('Jeito'));
      await tester.does(button(RegExp('^Calmo')));
      await tester.does(button('Pronto'));
      expect(isFocused(tester, button('Mudar o rosto')), isTrue);
      await tester.entersOn(button('Salvar'));
      expect(asked(served), isEmpty);
      await tester.pump(const Duration(seconds: 1));
      await tester.does(button('Salvar'));
      expect(asked(served).single.look!.temperament, TemperamentKnown.calm);
      served.saves();
      await tester.pumpAndSettle();
      await tester.hushed();
    });

    for (final (reason, says) in [
      (CommandRejectionKnown.nameTaken, 'Esse nome já está em uso. Escolha outro.'),
      (
        CommandRejectionKnown.computerUnreachable,
        'Nada mudou. O que você preencheu continua aqui. Veja se o computador está ligado e tente de novo.',
      ),
      (CommandRejectionKnown.notFound, 'Nada mudou. O que você preencheu continua aqui.'),
    ]) {
      testWidgets('refused with ${reason.name} keeps what was filled in', (tester) async {
        final (served, history) = await open(tester);
        await tester.write('Nome', 'Íris Maria');
        await tester.pumpAndSettle();
        await tester.does(button('Salvar'));
        FocusManager.instance.primaryFocus!.unfocus();
        served.refuse<EditBot>(reason);
        await tester.pumpAndSettle();
        sees(tester, says);
        expect(writtenIn(tester, 'Nome'), 'Íris Maria');
        expect(history.hash, page.hash);
        expect(button(reason == CommandRejectionKnown.nameTaken ? 'Salvar' : 'Tentar de novo'), findsOneWidget);
        if (reason == CommandRejectionKnown.nameTaken) expect(isFocused(tester, field('Nome')), isTrue);
      });
    }

    testWidgets('does not save a name that another bot has, nor an empty one', (tester) async {
      final (served, _) = await open(tester);
      await tester.write('Nome', '');
      await tester.pumpAndSettle();
      await tester.does(button('Salvar'));
      sees(tester, 'Escreva um nome.');
      expect(isFocused(tester, field('Nome')), isTrue);
      await tester.write('Nome', 'Vega');
      await tester.pumpAndSettle();
      seesNot(tester, 'Escreva um nome.');
      await tester.does(button('Salvar'));
      sees(tester, 'Já existe um bot chamado Vega. Escolha outro nome.');
      expect(asked(served), isEmpty);
    });

    testWidgets('says when how the bot works cannot be read, and reads it again', (tester) async {
      final (served, _) = await open(
        tester,
        state: oficina().copyWith(
          settings: {
            iris: const SettingsRead(isStale: true, reason: Rejected(CommandRejectionKnown.computerUnreachable)),
          },
        ),
        first: (served) => served.silent = true,
      );
      final read = served.client.commandsOf<ReadBotSettings>().isEmpty;
      if (!read) {
        served.refuse<ReadBotSettings>(CommandRejectionKnown.computerUnreachable);
        await tester.pumpAndSettle();
      }
      sees(tester, 'O computador não respondeu.');
      expect(button(folderRow), findsNothing);
      served.silent = false;
      await tester.does(button('Tentar de novo'), served);
      expect(button(folderRow), findsOneWidget);
    });

    testWidgets('offers no pause at a lock where the service pauses none', (tester) async {
      await open(
        tester,
        state: oficina(
          activity: BotActivityKnown.working,
          abilities: {
            AbilityKnown.makeBots,
            AbilityKnown.existingFolders,
            AbilityKnown.editBots,
            AbilityKnown.changeFolder,
          },
        ),
      );
      await tester.does(button(folderRow));
      sees(tester, 'Isto só muda com o trabalho terminado ou em pausa.');
      expect(button('Pausar agora'), findsNothing);
      expect(button(RegExp('^Remover')), findsNothing);
    });

    testWidgets('has nothing to write in where the service only removes', (tester) async {
      await open(tester, state: oficina(abilities: {AbilityKnown.makeBots, AbilityKnown.removeBots}));
      expect(find.byType(LineField), findsNothing);
      expect(button('Mudar o rosto'), findsNothing);
      expect(button(folderRow), findsNothing);
      expect(button(RegExp('^Remover')), findsOneWidget);
    });

    testWidgets('keeps the focus in the row whose choices the work of the bot took away', (tester) async {
      final (served, _) = await open(tester);
      await faster(tester);
      final choice = button(RegExp(r'^Sonnet 5\.6'));
      Focus.of(tester.element(find.descendant(of: choice, matching: find.byType(Text)).first)).requestFocus();
      await tester.pumpAndSettle();
      expect(isFocused(tester, choice), isTrue);
      served.does(BotActivityKnown.working);
      await tester.pumpAndSettle();
      sees(tester, 'Íris está trabalhando.');
      expect(choice, findsNothing);
      expect(isFocused(tester, button(modelRow)), isTrue);
    });

    for (final (what, isChanged, says) in [
      ('with changes', true, 'Íris saiu do app. As mudanças que você fazia não foram salvas.'),
      ('with none', false, 'Íris saiu. A conversa ficou para leitura.'),
    ]) {
      testWidgets('says that another device removed the bot, $what', (tester) async {
        final (served, history) = await open(tester);
        if (isChanged) await rename(tester);
        served.removes(iris);
        await tester.pumpAndSettle();
        sees(tester, says);
        expect(history.hash, '#/');
        await tester.hushed();
      });
    }

    testWidgets('has the app hold what is not saved, only while there are changes', (tester) async {
      final (served, _) = await open(tester);
      expect(hasBotEdit(served.client.state), isFalse);
      await rename(tester);
      expect(hasBotEdit(served.client.state), isTrue);
      await tester.write('Função', 'Alertas');
      await tester.pumpAndSettle();
      expect(hasBotEdit(served.client.state), isFalse);
      expect(button('Salvar'), findsNothing);
    });

    testWidgets('goes back with Escape, and with the back of the device', (tester) async {
      final (_, history) = await open(tester);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(history.hash, '#/');
      await tester.go(page);
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(history.hash, '#/');
    });

    testWidgets('opens on the row that it was opened for, and shows it', (tester) async {
      await open(tester, at: FixedRoute.home, size: const Size(390, 500));
      openBotEdit(tester.element(find.byType(Press).first), iris, fold: EditFold.remove);
      await tester.pumpAndSettle();
      expect(isOpen(tester, RegExp('^Remover Sai')), isTrue);
      expect(tester.getBottomLeft(button(RegExp('^Remover Íris'))).dy, lessThan(500));
    });
  });

  group('a bot at work', () {
    final locks = [folderRow, modelRow, RegExp('^Como age')];

    testWidgets('takes at once its name and what it publishes, and has a lock on the rest', (tester) async {
      final (served, _) = await open(tester, state: oficina(activity: BotActivityKnown.working));
      sees(tester, 'Íris está trabalhando. O que está com cadeado espera o trabalho terminar. O resto muda na hora.');
      for (final part in locks) {
        expect(find.descendant(of: button(part), matching: find.byWidgetPredicate(isLock)), findsOneWidget);
        await tester.does(button(part));
        sees(tester, 'Íris está trabalhando. Isto só muda com o trabalho terminado ou em pausa. Pausar agora');
      }
      await tester.does(button(RegExp('^Para publicar')));
      seesNot(tester, 'Isto só muda');
      await tester.does(button(RegExp('^Pergunta sempre')));
      await rename(tester);
      await tester.does(button('Salvar'));
      expect((asked(served).single.job, asked(served).single.publishes), (newJob, PublishesKnown.asksAlways));
    });

    testWidgets('opens what was locked once it is paused, with Pausar agora', (tester) async {
      final (served, _) = await open(tester, state: oficina(activity: BotActivityKnown.working));
      await tester.does(button(folderRow));
      await tester.does(button('Pausar agora'));
      expect(served.client.commandsOf<PauseBot>().single.botId, iris);
      served.client.accept(served.client.idOf<PauseBot>());
      served
        ..does(BotActivityKnown.paused)
        ..changesBot(iris, (bot) => botLike(bot, paused: true));
      await tester.pumpAndSettle();
      sees(tester, 'Íris está em pausa.');
      expect(button('Trocar a pasta'), findsOneWidget);
      seesNot(tester, 'O que está com cadeado');
      await tester.hushed();
    });

    testWidgets('does not save what waits: the page shows why', (tester) async {
      final (served, _) = await open(tester);
      await faster(tester);
      served.does(BotActivityKnown.working);
      await tester.pumpAndSettle();
      await tester.does(button(folderRow));
      await tester.does(button('Salvar'));
      expect(isOpen(tester, modelRow), isTrue);
      expect(asked(served), isEmpty);
    });

    testWidgets('has the folder and the model that were chosen before set aside, and saves the rest', (tester) async {
      final (served, history) = await open(tester);
      await moves(tester, served);
      await faster(tester);
      await rename(tester);
      served.does(BotActivityKnown.working);
      await tester.pumpAndSettle();
      sees(tester, 'O que você escolheu aqui fica de lado até lá. O resto você já pode salvar.');
      await tester.does(button('Salvar'));
      final EditBot(:job, :folder, :strength) = asked(served).single;
      expect((job, folder, strength), (newJob, null, null));
      served.saves();
      await tester.pumpAndSettle();
      sees(tester, 'Salvo. O que está com cadeado continua de lado.');
      expect(history.hash, page.hash);
      await tester.hushed();
      await tester.does(button('Manter como está'));
      seesNot(tester, 'O que você escolheu aqui');
      await tester.does(button(folderRow));
      await tester.does(button('Manter a pasta de antes'));
      expect(button('Salvar'), findsNothing);
    });
  });

  group('an answer that was lost with the connection', () {
    Saving lost(Served served) => served.client.state.savings[iris]!.now(const Unsure());

    testWidgets('is not known on the page, and then nothing changed', (tester) async {
      final (served, _) = await open(tester);
      await rename(tester);
      await tester.does(button('Salvar'));
      served.client.change((s) => s.copyWith(savings: {iris: lost(served)}));
      await tester.pumpAndSettle();
      sees(tester, 'A conexão caiu antes da resposta. Ainda não dá para saber se mudou.');
      seesNot(tester, 'Nada mudou.');
      expect(isOff(tester, 'Salvando'), isTrue);
      served.client.change((s) => s.copyWith(savings: {iris: s.savings[iris]!.now(const Failed(Unheard.noAnswer))}));
      await tester.pumpAndSettle();
      sees(tester, 'Nada mudou. O que você preencheu continua aqui.');
      seesNot(tester, 'Ainda não dá para saber');
    });

    for (final (reason, says) in [
      (Unheard.noAnswer, 'As mudanças de Íris não foram salvas. O computador do FoldBots não respondeu.'),
      (Unheard.neverKnown, 'Não deu para saber se Íris mudou. Confira antes de tentar de novo.'),
    ]) {
      testWidgets('says away from its page which bot it was: ${reason.name}', (tester) async {
        final (served, _) = await open(tester);
        await rename(tester);
        await tester.does(button('Salvar'));
        await tester.does(button('Voltar'));
        seesNot(tester, 'não foram salvas');
        served.client.change((s) => s.copyWith(savings: {iris: s.savings[iris]!.now(Failed(reason))}));
        await tester.pumpAndSettle();
        sees(tester, says);
        expect(served.client.state.savings, isEmpty);
        await tester.hushed();
      });
    }

    testWidgets('does not say that the bot stays while it may still leave', (tester) async {
      final (served, _) = await open(tester);
      await tester.does(button(RegExp('^Remover')));
      await tester.does(button('Remover Íris'));
      await tester.armed();
      await tester.does(button('Confirmar: remover'));
      served.client.change((s) => s.copyWith(botRemovals: {iris: const Unsure()}));
      await tester.pumpAndSettle();
      sees(tester, 'A conexão caiu antes da resposta. Ainda não dá para saber se o bot saiu.');
      expect(isOff(tester, 'Removendo'), isTrue);
      await tester.does(button('Voltar'));
      served.removes(iris);
      await tester.pumpAndSettle();
      sees(tester, 'Íris saiu. A conversa ficou para leitura.');
      await tester.hushed();
    });
  });

  group('another folder', () {
    testWidgets('guards Save on return from the folder', (tester) async {
      final (served, _) = await open(tester);
      await moves(tester, served, wait: false);
      await tester.does(button('Salvar'));
      expect(button('Salvar'), findsOneWidget);
      await tester.pump(const Duration(seconds: 1));
      await tester.does(button('Salvar'));
      expect(button('Confirmar: trocar a pasta'), findsOneWidget);
    });

    testWidgets('is not thrown away, with the rest, by a double tap on Cancelar', (tester) async {
      final (served, _) = await open(tester);
      await moves(tester, served);
      await tester.does(button('Salvar'));
      await tester.does(button('Cancelar'));
      await tester.does(button('Descartar'));
      expect(button('Manter a pasta de antes'), findsOneWidget);
      await tester.armed();
      await tester.does(button('Descartar'));
      sees(tester, 'Voltou ao que era.');
      expect(asked(served), isEmpty);
      await tester.hushed();
    });

    testWidgets('says before what is forgotten, and asks for a second press that is no double tap', (tester) async {
      final (served, _) = await open(tester);
      await tester.does(button(folderRow));
      sees(tester, 'Se você trocar a pasta, Íris esquece o que vocês conversaram. Os arquivos ficam onde estão.');
      await moves(tester, served);
      sees(
        tester,
        'Íris vai esquecer o que vocês conversaram. Voltar para a pasta antiga não traz a memória de volta.',
      );
      await tester.does(button('Salvar'));
      await tester.does(button('Confirmar: trocar a pasta'));
      expect(asked(served), isEmpty);
      await tester.armed();
      await tester.does(button('Confirmar: trocar a pasta'));
      expect((asked(served).single.folder! as UseFolder).path, const FolderPath('Projetos/cartazes'));
      served.saves();
      await tester.pumpAndSettle();
      sees(tester, 'Salvo. Íris começa do zero na pasta nova.');
      await tester.hushed();
    });

    testWidgets('asks nothing for a bot that keeps its folder', (tester) async {
      final (served, _) = await open(tester);
      await moves(tester, served);
      await tester.does(button('Manter a pasta de antes'));
      expect(button('Salvar'), findsNothing);
      await rename(tester);
      await tester.does(button('Salvar'));
      expect((asked(served).single.job, asked(served).single.folder), (newJob, null));
    });

    for (final how in ['Escape', 'Cancelar']) {
      testWidgets('is not asked about any more after $how, and the page stays with what was filled in', (tester) async {
        final (served, history) = await open(tester);
        await moves(tester, served);
        await tester.does(button('Salvar'));
        expect(button('Confirmar: trocar a pasta'), findsOneWidget);
        if (how == 'Escape') {
          await tester.sendKeyEvent(LogicalKeyboardKey.escape);
          await tester.pumpAndSettle();
        } else {
          await tester.does(button('Cancelar'));
        }
        expect(button('Salvar'), findsOneWidget);
        expect(history.hash, page.hash);
        expect(asked(served), isEmpty);
      });
    }

    testWidgets('is asked about once another device frees the name that stopped it', (tester) async {
      final (served, _) = await open(tester);
      await tester.write('Nome', 'Vega');
      await moves(tester, served);
      served.changesBot(botNamed('Vega'), (bot) => botLike(bot, name: 'Lira'));
      await tester.pumpAndSettle();
      await tester.does(button('Salvar'));
      expect(asked(served), isEmpty);
      await tester.armed();
      await tester.does(button('Confirmar: trocar a pasta'));
      expect(asked(served).single.name, 'Vega');
      expect((asked(served).single.folder! as UseFolder).path, const FolderPath('Projetos/cartazes'));
    });

    for (final (what, before, change) in <(String, void Function(Served), void Function(Served))>[
      (
        'the name that stopped it is free',
        (served) => served.client.changeEdit((_, _) => const BotChanges(name: 'Vega')),
        (served) => served.changesBot(botNamed('Vega'), (bot) => botLike(bot, name: 'Lira')),
      ),
      (
        'the bot stopped working',
        (served) => served.does(BotActivityKnown.working),
        (served) => served.does(BotActivityKnown.idle),
      ),
    ]) {
      testWidgets('is not sent by a press that comes before the page shows that $what', (tester) async {
        final (served, _) = await open(tester);
        await moves(tester, served);
        before(served);
        await tester.pumpAndSettle();
        change(served);
        await tester.tap(button('Salvar'));
        expect(asked(served), isEmpty);
        await tester.pumpAndSettle();
        sees(tester, 'Íris vai esquecer o que vocês conversaram.');
        await tester.does(button('Salvar'));
        expect(button('Confirmar: trocar a pasta'), findsOneWidget);
        expect(asked(served), isEmpty);
      });
    }

    for (final (what, change) in [
      ('something else changed too', const BotChanges(acts: ActsKnown.asksFirst)),
      ('the folder is another one', const BotChanges(folder: PlacePick(FolderPath('Projetos/loja'), isNew: false))),
    ]) {
      testWidgets('is asked about again when $what between the two presses', (tester) async {
        final (served, _) = await open(tester);
        await moves(tester, served);
        await tester.does(button('Salvar'));
        await tester.armed();
        served.client.changeEdit((_, _) => change);
        await tester.tap(button('Confirmar: trocar a pasta'));
        expect(asked(served), isEmpty);
        await tester.pumpAndSettle();
        await tester.does(button('Salvar'));
        await tester.armed();
        served.client.changeEdit((_, _) => const BotChanges(strength: StrengthKnown.fastest));
        await tester.pumpAndSettle();
        expect(button('Confirmar: trocar a pasta'), findsNothing);
        expect(asked(served), isEmpty);
      });
    }

    testWidgets('is asked about no more once the owner asks to remove the bot', (tester) async {
      final (served, _) = await open(tester);
      await moves(tester, served);
      await tester.does(button('Salvar'));
      // As from the menu of the bot's row in the list.
      openBotEdit(tester.element(find.byType(Press).first), iris, fold: EditFold.remove);
      await tester.pumpAndSettle();
      expect(button('Confirmar: trocar a pasta'), findsOneWidget);
      await tester.does(button('Remover Íris'));
      expect(button('Confirmar: remover'), findsOneWidget);
      expect(button('Confirmar: trocar a pasta'), findsNothing);
    });

    testWidgets('refused by the computer says so in its row', (tester) async {
      final (served, _) = await open(tester);
      await moves(tester, served);
      await tester.does(button('Salvar'));
      await tester.armed();
      await tester.does(button('Confirmar: trocar a pasta'));
      await tester.does(button(modelRow));
      served.refuse<EditBot>(CommandRejectionKnown.folderRefused, problem: FolderProblemKnown.takenByBot, bot: 'Vega');
      await settle(tester, served);
      expect(isOpen(tester, folderRow), isTrue);
      sees(tester, 'Vega agora usa “cartazes” ou uma pasta ligada a ela. Escolha outra pasta.');
      sees(tester, 'Nada foi salvo ainda.');
      seesNot(tester, 'As outras mudanças');
    });

    testWidgets('refused by the computer says that the other changes are still there', (tester) async {
      final (served, _) = await open(tester);
      await rename(tester);
      await moves(tester, served);
      await tester.does(button('Salvar'));
      await tester.armed();
      await tester.does(button('Confirmar: trocar a pasta'));
      served.refuse<EditBot>(CommandRejectionKnown.folderRefused, problem: FolderProblemKnown.takenByBot, bot: 'Vega');
      await settle(tester, served);
      sees(tester, 'Nada foi salvo ainda. As outras mudanças continuam aqui.');
      expect(writtenIn(tester, 'Função'), newJob);
    });

    testWidgets('is not moved when the bot starts to work between the two presses', (tester) async {
      final (served, _) = await open(tester);
      await moves(tester, served);
      await tester.does(button('Salvar'));
      await tester.armed();
      served.does(BotActivityKnown.working);
      await tester.pumpAndSettle();
      expect(button('Confirmar: trocar a pasta'), findsNothing);
      await tester.does(button('Salvar'));
      await tester.armed();
      expect(asked(served), isEmpty);
    });

    testWidgets('that this device put it in says that the others show it', (tester) async {
      final notice = leftIn('convites');
      await open(
        tester,
        state: oficina(
          devices: 2,
          bots: [
            bot('Íris', job: 'Alertas', folderNotice: notice),
            bot('Vega', job: 'Fotos'),
          ],
        ).copyWith(clientId: (notice.clientId,)),
      );
      await tester.does(button(folderRow));
      sees(tester, 'Seus outros aparelhos mostram um aviso sobre esta pasta. Só um deles pode dispensá-lo.');
    });
  });

  group('a bot that is removed', () {
    final row = RegExp('^Remover');
    const button1 = 'Remover Íris';
    List<RemoveBot> removals(Served served) => served.client.commandsOf<RemoveBot>();

    testWidgets('says before what goes and what stays, and goes only at a second press that is no double tap', (
      tester,
    ) async {
      final (served, history) = await open(tester);
      await tester.does(button(row));
      sees(
        tester,
        'Sai O bot, a memória dele e as rotinas que você deu a ele. Também sai do canal #suporte. '
        'Fica A pasta, com todos os arquivos. Fica A conversa, só para leitura.',
      );
      await tester.does(button(button1));
      await tester.does(button('Confirmar: remover'));
      expect(removals(served), isEmpty);
      await tester.armed();
      await tester.does(button('Confirmar: remover'));
      expect(removals(served).single.botId, iris);
      expect(isOff(tester, 'Removendo'), isTrue);
      served
        ..removes(iris)
        ..client.accept(served.client.idOf<RemoveBot>());
      await tester.pumpAndSettle();
      sees(tester, 'Íris saiu. A conversa ficou para leitura.');
      expect(history.hash, '#/');
      await tester.hushed();
    });

    testWidgets('leads home, and not to the conversation that its page was opened from', (tester) async {
      final (served, history) = await open(tester, at: EditBotRoute(EditPart.all, iris, back: talkWith('Íris')));
      await tester.does(button(row));
      await tester.does(button(button1));
      await tester.armed();
      await tester.does(button('Confirmar: remover'));
      served.removes(iris);
      await tester.pumpAndSettle();
      expect(history.hash, '#/');
      await tester.hushed();
    });

    testWidgets('and was not, says so away from its page', (tester) async {
      final (served, _) = await open(tester);
      await tester.does(button(row));
      await tester.does(button(button1));
      await tester.armed();
      await tester.does(button('Confirmar: remover'));
      await tester.does(button('Voltar'));
      served.refuse<RemoveBot>(CommandRejectionKnown.computerUnreachable);
      await tester.pumpAndSettle();
      sees(tester, 'Íris não saiu.');
      expect(served.client.state.botRemovals, isEmpty);
      await tester.hushed();
    });

    for (final how in ['Escape', 'Cancelar']) {
      testWidgets('stays when the owner takes it back with $how', (tester) async {
        final (served, history) = await open(tester);
        await tester.does(button(row));
        await tester.does(button(button1));
        if (how == 'Escape') {
          await tester.sendKeyEvent(LogicalKeyboardKey.escape);
          await tester.pumpAndSettle();
        } else {
          await tester.does(button('Cancelar'));
          expect(isFocused(tester, button(button1)), isTrue);
        }
        expect(button(button1), findsOneWidget);
        expect(history.hash, page.hash);
        expect(removals(served), isEmpty);
      });
    }

    testWidgets('keeps the focus in its button, while it is removed and after a refusal', (tester) async {
      final (served, _) = await open(tester);
      await tester.does(button(row));
      await tester.entersOn(button(button1));
      await tester.armed();
      await tester.entersOn(button('Confirmar: remover'));
      expect(isFocused(tester, button('Removendo')), isTrue);
      hearsBusy('Removendo');
      served.refuse<RemoveBot>(CommandRejectionKnown.computerUnreachable);
      await tester.pumpAndSettle();
      expect(isFocused(tester, button(button1)), isTrue);
    });

    testWidgets('stays when what goes with it changed after the page was last drawn', (tester) async {
      final (served, _) = await open(tester);
      await tester.does(button(row));
      await tester.does(button(button1));
      await tester.armed();
      served.does(BotActivityKnown.working);
      await tester.tap(button('Confirmar: remover'));
      expect(removals(served), isEmpty);
      await tester.pumpAndSettle();
      expect(button(button1), findsOneWidget);
    });

    testWidgets('is said to be there still when the service refuses', (tester) async {
      final (served, _) = await open(tester);
      await tester.does(button(row));
      await tester.does(button(button1));
      await tester.armed();
      await tester.does(button('Confirmar: remover'));
      served.refuse<RemoveBot>(CommandRejectionKnown.computerUnreachable);
      await tester.pumpAndSettle();
      sees(tester, 'Nada foi removido.');
      expect(button(button1), findsOneWidget);
    });

    for (final (what, change, now) in <(String, void Function(Served), String)>[
      ('its name', (served) => served.changesBot(iris, (bot) => botLike(bot, name: 'Iara')), 'Remover Iara'),
      ('its work', (served) => served.does(BotActivityKnown.working), button1),
      (
        'its channels',
        (served) => served.client.change(
          (s) => s.copyWith(
            channels: [
              for (final each in s.channels)
                if (each.name == null) each,
            ],
          ),
        ),
        button1,
      ),
    ]) {
      testWidgets('is asked about again when $what changed between the two presses', (tester) async {
        final (served, _) = await open(tester);
        await tester.does(button(row));
        await tester.does(button(button1));
        await tester.armed();
        change(served);
        await tester.pumpAndSettle();
        expect(button('Confirmar: remover'), findsNothing);
        await tester.does(button(now));
        expect(removals(served), isEmpty);
        await tester.armed();
        await tester.does(button('Confirmar: remover'));
        expect(removals(served), hasLength(1));
      });
    }
  });

  group('a pause', () {
    testWidgets('is one press, and says so, and so is its end', (tester) async {
      final (served, _) = await open(tester);
      await tester.does(button(RegExp('^Pausar')));
      expect(served.client.commandsOf<PauseBot>(), hasLength(1));
      expect(isOff(tester, RegExp('^Pausar')), isTrue);
      await tester.does(button(RegExp('^Pausar')));
      expect(served.client.commandsOf<PauseBot>(), hasLength(1));
      served.client.accept(served.client.idOf<PauseBot>());
      served.changesBot(iris, (bot) => botLike(bot, paused: true));
      await tester.pumpAndSettle();
      sees(tester, 'Íris está em pausa.');
      await tester.hushed();
      await tester.does(button(RegExp('^Retomar')));
      served.client.accept(served.client.idOf<ResumeBot>());
      served.changesBot(iris, (bot) => botLike(bot, paused: false));
      await tester.pumpAndSettle();
      sees(tester, 'Íris voltou.');
      await tester.hushed();
    });

    testWidgets('keeps the focus in its row', (tester) async {
      final (served, _) = await open(tester);
      final row = button(RegExp('^Pausar'));
      await tester.entersOn(row);
      expect((isOff(tester, RegExp('^Pausar')), isFocused(tester, row)), (true, true));
      served.refuse<PauseBot>(CommandRejectionKnown.computerUnreachable);
      await tester.pumpAndSettle();
      expect(isFocused(tester, row), isTrue);
      await tester.hushed();
    });

    testWidgets('that the service refuses says that nothing changed', (tester) async {
      final (served, _) = await open(tester);
      await tester.does(button(RegExp('^Pausar')));
      served.refuse<PauseBot>(CommandRejectionKnown.computerUnreachable);
      await tester.pumpAndSettle();
      sees(tester, 'Nada mudou. O computador do FoldBots não respondeu.');
      await tester.hushed();
    });
  });

  testWidgets('an event that the page does not show builds nothing of it again', (tester) async {
    final (served, _) = await open(tester);
    final edit = find.byKey(ValueKey(('editing', iris)));
    for (final event in <ClientState Function(ClientState)>[
      (s) => doing(s, 'Vega', BotActivityKnown.working),
      (s) => hears(s, talkWith('Vega'), said('chegou')),
    ]) {
      final rebuilt = await rebuiltBy(tester, () => served.client.change(event));
      expect(rebuilt.length, outside(rebuilt, edit).length);
    }
  });

  for (final (size, scale) in [(phone, 1.0), (phone, 2.0), (halves, 1.0), (side, 1.0), (side, 2.0), (three, 1.0)]) {
    testWidgets('fits at ${size.width.round()} with the text at $scale', (tester) async {
      final (served, _) = await open(tester, size: size, textScale: scale);
      await tester.write('Nome', 'Bartolomeu Montenegro Cavalcanti');
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      await moves(tester, served);
      await tester.does(button('Salvar'));
      expect(tester.takeException(), isNull);
      await tester.does(button('Cancelar'));
      await tester.does(button(RegExp('^Remover')));
      await tester.does(button('Remover Íris'));
      expect(tester.takeException(), isNull);
    });
  }
}
