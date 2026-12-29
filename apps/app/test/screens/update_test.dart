import 'package:app/routes/route.dart';
import 'package:app/screens/update/update_screen.dart';
import 'package:app/ui/avatar.dart';
import 'package:app/ui/press.dart';
import 'package:app/words/native_pt_br.dart';
import 'package:app/words/time.dart';
import 'package:app/words/words.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart';
import 'update_kit.dart';

/// The page of updates: `update.test.tsx` and `update.test.ts` of the React app.
const page = '#/ajustes/atualizacao';

/// Longer than a question was on screen before a press answers it.
const _armed = Duration(milliseconds: 600);

String plain(String text) => text.replaceAll(RegExp('[\u2068\u2069]'), '').replaceAll('\u00a0', ' ');

void main() {
  setUpAll(loadFonts);
  setUp(() => deviceNow = () => updateNow);
  tearDown(() => deviceNow = DateTime.now);

  late FakeClient client;
  Future<void> open(
    WidgetTester tester,
    ClientState state, {
    String at = page,
    Size size = phone,
    double textScale = 1,
    TestDevice? device,
  }) async {
    client = FakeClient(state);
    await showApp(tester, client: client, at: at, size: size, textScale: textScale, device: device);
  }

  Future<void> openOn(WidgetTester tester, String name, {Size size = phone}) =>
      open(tester, updating(updates[name]!()), size: size);

  /// Everything written on the page, in order.
  List<String> texts(WidgetTester tester) => [
    for (final each in tester.widgetList<RichText>(
      find.descendant(of: find.byType(UpdateScreen), matching: find.byType(RichText)),
    ))
      plain(each.text.toPlainText()),
  ];
  List<String> buttons(WidgetTester tester) => [
    for (final each
        in find
            .descendant(
              of: find.byKey(const ValueKey('the card')),
              matching: find.byWidgetPredicate((widget) => widget is Press),
            )
            .evaluate())
      plain(
        tester
            .widget<RichText>(find.descendant(of: find.byWidget(each.widget), matching: find.byType(RichText)).first)
            .text
            .toPlainText(),
      ),
  ];
  Future<void> press(WidgetTester tester, String says, [Duration then = Duration.zero]) async {
    await tester.ensureVisible(find.text(says));
    await tester.tap(find.text(says));
    await tester.pumpAndSettle();
    await tester.pump(then);
  }

  void becomes(HeldUpdate update) => client.change((state) => state.copyWith(update: update));
  String toast(WidgetTester tester) => plain(toasterOf(tester).value ?? '');

  group('says what the service said', () {
    const says = {
      'looking': ('Procurando', 'Procurando uma versão nova…', <String>[], ''),
      'current': (
        'Em dia',
        'Você já tem a versão mais nova.',
        ['Procurar de novo'],
        'Ela é de 23 de dezembro. O FoldBots só procura outra quando você abre esta página.',
      ),
      'noAnswer': (
        'Sem resposta',
        'Não deu para procurar.',
        ['Tentar de novo'],
        'O computador não conseguiu falar com o lugar de onde vêm as versões. Veja se ele está com internet. Nada mudou.',
      ),
      'offer': (
        'Versão nova',
        'Há uma versão nova, de 28 de dezembro.',
        ['Atualizar'],
        'A conversa abre no ponto em que você parou de ler.',
      ),
      'offerInternal': (
        'Versão nova',
        'Há uma versão nova, de 28 de dezembro.',
        ['Atualizar'],
        'Só correções internas.',
      ),
      'offerFive': (
        'Versão nova',
        'Há uma versão nova, de 28 de dezembro.',
        ['Atualizar'],
        'Os avisos de pasta dizem qual aparelho os fez.',
      ),
      'offerMore': ('Versão nova', 'Há uma versão nova, de 28 de dezembro.', ['Atualizar'], 'E mais 4 mudanças.'),
      'offerOneMore': ('Versão nova', 'Há uma versão nova, de 28 de dezembro.', ['Atualizar'], 'E mais 1 mudança.'),
      'offerSameDay': (
        'Versão nova',
        'Há uma versão nova, de 28 de dezembro, 11:40.',
        ['Atualizar'],
        'Versão de 28 de dezembro, 09:05',
      ),
      'offerOld': (
        'Versão nova',
        'Há uma versão nova, de 28 de dezembro.',
        ['Atualizar'],
        'Não deu para procurar outra mais nova agora.',
      ),
      'fetching': ('Atualizando', 'Baixando a versão nova.', ['Cancelar a atualização'], 'Começou às 14:20.'),
      'building': (
        'Atualizando',
        'Montando a versão nova.',
        ['Cancelar a atualização'],
        'Tudo continua funcionando, e você pode sair daqui.',
      ),
      'otherBuilding': (
        'Atualizando',
        'Montando a versão nova.',
        ['Cancelar a atualização'],
        'Começou às 14:20, por Notebook.',
      ),
      'atComputer': (
        'Atualizando',
        'Montando a versão nova.',
        ['Cancelar a atualização'],
        'Começou às 14:20, no computador.',
      ),
      'leaving': ('Cancelando', 'Cancelando a atualização…', <String>[], 'Tudo continua funcionando.'),
      'left': (
        'Cancelada',
        'A atualização foi cancelada.',
        ['Ver a versão nova'],
        'Nada mudou. Você continua na versão de 23 de dezembro.',
      ),
      'leftElsewhere': (
        'Cancelada',
        'A atualização foi cancelada.',
        ['Ver a versão nova'],
        'Cancelada às 14:20, por Notebook.',
      ),
      'changing': (
        'Atualizando',
        'Trocando de versão.',
        <String>[],
        'O FoldBots volta sozinho em alguns minutos. Você não precisa fazer nada.',
      ),
      'late': ('Atualizando', 'Está demorando mais que o normal.', ['Copiar'], 'scripts/first-bot.sh status'),
      'unknownPhase': ('Atualizando', 'O FoldBots está sendo atualizado.', <String>[], 'Começou às 14:20.'),
      'done': (
        'Atualizado',
        'O FoldBots está na versão de 28 de dezembro.',
        <String>[],
        'As conversas continuam onde estavam. Se um bot parou no meio e não continuar sozinho, peça de novo.',
      ),
      'failedNoRoom': (
        'Não atualizou',
        'A atualização não deu certo, e nada mudou.',
        ['Tentar de novo'],
        'Faltou espaço no computador.',
      ),
      'failedNetworkLost': (
        'Não atualizou',
        'A atualização não deu certo, e nada mudou.',
        ['Tentar de novo'],
        'Quando ela voltar, tente de novo.',
      ),
      'failedCannotBuild': (
        'Não atualizou',
        'A atualização não deu certo, e nada mudou.',
        ['Tentar de novo'],
        'A versão nova não pôde ser montada.',
      ),
      'failedInterrupted': (
        'Não atualizou',
        'A atualização não deu certo, e nada mudou.',
        ['Tentar de novo'],
        'O computador desligou no meio.',
      ),
      'failedUnknown': (
        'Não atualizou',
        'A atualização não deu certo, e nada mudou.',
        ['Tentar de novo'],
        'O computador não disse o motivo.',
      ),
      'historyChanged': (
        'Não atualizou',
        'O histórico das versões mudou.',
        ['Copiar'],
        'Veja no computador antes de continuar.',
      ),
      'failedThreeTimes': (
        'No computador',
        'Esta versão já falhou 3 vezes.',
        ['Copiar'],
        'scripts/first-bot.sh update',
      ),
      'computer': (
        'No computador',
        'Esta atualização precisa ser feita no computador.',
        ['Copiar'],
        'É a versão de 28 de dezembro. No computador, abra a pasta do FoldBots e rode este comando.',
      ),
      'wentBack': (
        'Não atualizou',
        'A versão nova não ligou, e o FoldBots voltou para a de 23 de dezembro.',
        ['Procurar de novo'],
        'Nenhuma conversa se perdeu. Se um bot parou no meio e não continuar sozinho, peça de novo.',
      ),
      'ended': (
        'Terminou',
        'A última atualização terminou.',
        ['Procurar de novo'],
        'O FoldBots está na versão de 23 de dezembro.',
      ),
    };
    for (final MapEntry(key: name, value: (head, title, presses, more)) in says.entries) {
      testWidgets(name, (tester) async {
        await openOn(tester, name);
        final all = texts(tester);
        expect(all, containsAll([head, title]));
        if (more.isNotEmpty) expect(all, contains(more));
        expect(buttons(tester), presses);
        expect(client.commands, isEmpty, reason: 'it was looked for a moment ago');
        expect(all.join(), isNot(matches('offer-|version-|run-')), reason: 'a version is known by its date');
      });
    }
  });

  testWidgets('has a title that takes the focus, and goes back to its row', (tester) async {
    await openOn(tester, 'current');
    expect(FocusManager.instance.primaryFocus!.debugLabel, 'the title of the page');
    expect(texts(tester), containsAll(['Atualização', 'Versão de 23 de dezembro']));
    await tester.tap(find.bySemanticsLabel(t.devices.back));
    await tester.pumpAndSettle();
    expect(tester.router.value, FixedRoute.settings);
    expect(FocusManager.instance.primaryFocus!.debugLabel, 'the row of the update');
  });

  testWidgets('has no way back beside the list, where Escape leaves the settings', (tester) async {
    await openOn(tester, 'current', size: three);
    expect(find.bySemanticsLabel(t.devices.back), findsNothing);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(tester.router.value, FixedRoute.home);
  });

  testWidgets('looks by itself once as it opens, and says so to who asks again within the minute', (tester) async {
    await openOn(tester, 'neverLooked');
    expect(client.commandsOf<CommandLookForUpdate>(), hasLength(1));
    expect(texts(tester), contains('Procurando uma versão nova…'));
    client.accept(client.idOf<CommandLookForUpdate>());
    becomes(updates['current']!());
    await tester.pumpAndSettle();
    await press(tester, 'Procurar de novo');
    expect(client.commandsOf<CommandLookForUpdate>(), hasLength(1));
    expect(toast(tester), 'Procurei há menos de um minuto. Espere um pouco.');
    becomes(held().copyWith(lookedAt: (-lookAgainMs,)));
    await press(tester, 'Procurar de novo');
    expect(client.commandsOf<CommandLookForUpdate>(), hasLength(2));
  });

  testWidgets('says that it was the owner\'s own computer that did not answer', (tester) async {
    await openOn(tester, 'neverLooked');
    client.reject(client.idOf<CommandLookForUpdate>(), CommandRejectionKnown.computerUnreachable);
    await tester.pumpAndSettle();
    expect(texts(tester), contains('O computador do FoldBots não respondeu. Veja se ele está ligado. Nada mudou.'));
  });

  testWidgets('counts who works now, and goes on counting', (tester) async {
    final bots = [
      for (final (name, activity) in [
        ('Bento', BotActivityKnown.working),
        ('Pipa', BotActivityKnown.thinking),
        ('Caju', BotActivityKnown.writing),
        ('Lua', BotActivityKnown.asking),
      ])
        bot(name, activity: activity),
    ];
    await open(tester, updating(updates['offer']!(), bots: bots));
    expect(texts(tester), contains('3 bots estão trabalhando agora, e 1 espera sua resposta.'));
    expect(texts(tester).join(), contains('O bot que estiver trabalhando ou esperando sua resposta na hora da troca'));
    expect(find.descendant(of: find.byType(UpdateScreen), matching: find.byType(Avatar)), findsNWidgets(3));
    client.change((state) => state.copyWith(bots: [bot('Bento')]));
    await tester.pumpAndSettle();
    expect(texts(tester), contains('Nenhum bot está trabalhando agora.'));
    expect(texts(tester).join(), contains('O bot que estiver trabalhando na hora da troca para no meio.'));
  });

  group('the second press', () {
    testWidgets('counts only after the question was on screen, and brings the version that was read', (tester) async {
      await openOn(tester, 'offer');
      await press(tester, 'Atualizar');
      await press(tester, 'Confirmar: atualizar');
      expect(client.commands, isEmpty);
      expect(find.text('Confirmar: atualizar'), findsOneWidget);
      await tester.pump(_armed);
      await press(tester, 'Confirmar: atualizar');
      expect(client.commandsOf<StartUpdate>().single.offerId, const UpdateOfferId('offer-1'));
      // On its way: the button is there, and does nothing.
      await press(tester, 'Confirmar: atualizar', _armed);
      expect(client.commandsOf<StartUpdate>(), hasLength(1));
      expect(find.text('Cancelar'), findsNothing);
    });

    for (final (how, back) in [
      ('Escape', (WidgetTester tester) => tester.sendKeyEvent(LogicalKeyboardKey.escape)),
      ('its button', (WidgetTester tester) => press(tester, 'Cancelar')),
    ]) {
      testWidgets('is taken back by $how, which stays on the page', (tester) async {
        await openOn(tester, 'offer');
        await press(tester, 'Atualizar', _armed);
        await back(tester);
        await tester.pumpAndSettle();
        expect(find.text('Atualizar'), findsOneWidget);
        expect(find.text('Cancelar'), findsNothing);
        expect(tester.router.value, FixedRoute.update);
        await press(tester, 'Atualizar', _armed);
        expect(client.commands, isEmpty);
      });
    }

    testWidgets('is taken back when a newer version came out between the two, and the page says so', (tester) async {
      await openOn(tester, 'offer');
      await press(tester, 'Atualizar', _armed);
      becomes(
        held(
          offer: offerOf(id: 'offer-2', changes: ['Uma mudança de agora.']),
        ),
      );
      await tester.pumpAndSettle();
      expect(texts(tester), contains('Uma mudança de agora.'));
      expect(toast(tester), 'Chegou uma versão ainda mais nova. Veja o que muda.');
      await press(tester, 'Atualizar', _armed);
      expect(client.commands, isEmpty);
      await press(tester, 'Confirmar: atualizar');
      expect(client.commandsOf<StartUpdate>().single.offerId, const UpdateOfferId('offer-2'));
    });

    testWidgets('is taken back by another version that looks the same', (tester) async {
      await openOn(tester, 'offer');
      await press(tester, 'Atualizar', _armed);
      becomes(held(offer: offerOf(id: 'offer-2')));
      await tester.pumpAndSettle();
      expect(find.text('Confirmar: atualizar'), findsNothing);
      expect(find.text('Atualizar'), findsOneWidget);
    });

    testWidgets('with no answer from the computer says so on the card, until the next one', (tester) async {
      await openOn(tester, 'offer');
      await press(tester, 'Atualizar', _armed);
      await press(tester, 'Confirmar: atualizar');
      client.reject(client.idOf<StartUpdate>(), CommandRejectionKnown.computerUnreachable);
      await tester.pumpAndSettle();
      const silent = 'A atualização não começou. O computador do FoldBots não respondeu.';
      expect(texts(tester), contains(silent));
      expect(toast(tester), '');
      await press(tester, 'Atualizar');
      expect(texts(tester), isNot(contains(silent)));
    });

    testWidgets('does nothing without a connection', (tester) async {
      await open(tester, updating(updates['offer']!()).copyWith(status: ConnectionStatus.offline));
      await press(tester, 'Atualizar', _armed);
      expect(find.text('Confirmar: atualizar'), findsNothing);
      expect(client.commands, isEmpty);
    });
  });

  testWidgets('leaving takes one press, and not one that came with the finger that said yes', (tester) async {
    await openOn(tester, 'building');
    await tester.pump(const Duration(milliseconds: 300));
    await press(tester, 'Cancelar a atualização');
    expect(client.commands, isEmpty);
    await tester.pump(_armed);
    await press(tester, 'Cancelar a atualização');
    expect(client.commandsOf<LeaveUpdate>().single.runId, runOfUpdate);
    expect(texts(tester), contains('Cancelando a atualização…'));
    expect(buttons(tester), isEmpty);
  });

  testWidgets('what was left leads to the version that is still there', (tester) async {
    await openOn(tester, 'left');
    await press(tester, 'Ver a versão nova');
    expect(texts(tester), contains('Há uma versão nova, de 28 de dezembro.'));
  });

  testWidgets('why it failed leads back to the version', (tester) async {
    await openOn(tester, 'failedNoRoom');
    await press(tester, 'Tentar de novo');
    expect(texts(tester), contains('Há uma versão nova, de 28 de dezembro.'));
    expect(client.commands, isEmpty);
  });

  testWidgets('shows the three steps, with what is done, what goes on and what comes', (tester) async {
    final semantics = tester.ensureSemantics();
    await openOn(tester, 'building');
    expect(texts(tester), contains('Passo 2 de 3'));
    expect(find.bySemanticsLabel(RegExp('^Baixar a versão nova, feito')), findsOneWidget);
    expect(find.bySemanticsLabel(RegExp('^Montar a versão nova, agora')), findsOneWidget);
    expect(find.bySemanticsLabel(RegExp('^Trocar de versão, falta')), findsOneWidget);
    double top(String says) => tester.getRect(find.text(says)).top;
    final steps = [
      for (final says in ['Baixar', 'Montar', 'Trocar'])
        top(says == 'Trocar' ? 'Trocar de versão' : '$says a versão nova'),
    ];
    expect((steps[1] - steps[0], steps[2] - steps[1]), (45, 61), reason: 'as far apart as in Lume');
    becomes(updates['changing']!());
    await tester.pumpAndSettle();
    expect(find.bySemanticsLabel(RegExp('^Trocar de versão, agora')), findsOneWidget);
    semantics.dispose();
  });

  testWidgets('keeps the focus when the card that had it goes', (tester) async {
    await openOn(tester, 'building');
    focusIn(tester, find.ancestor(of: find.text('Cancelar a atualização'), matching: find.byType(Press)));
    await tester.pump();
    becomes(updates['changing']!());
    await tester.pumpAndSettle();
    expect(FocusManager.instance.primaryFocus!.debugLabel, 'the page of updates');
  });

  testWidgets('copies the command that the computer needs', (tester) async {
    String? copied;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') copied = (call.arguments as Map)['text'] as String;
      return null;
    });
    addTearDown(() => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, null));
    await openOn(tester, 'computer');
    await press(tester, 'Copiar', const Duration(seconds: 3));
    expect(copied, 'scripts/first-bot.sh update');
  });

  testWidgets('is built again only by what it shows', (tester) async {
    await openOn(tester, 'offer');
    final rebuilt = await rebuiltBy(
      tester,
      () => client.change((state) => state.copyWith(abilities: {...state.abilities})),
    );
    expect(rebuilt.where((each) => outside([each], find.byType(UpdateScreen)).isEmpty), isEmpty);
  });

  group('the app itself', () {
    testWidgets('has a button of its own, beside that of the server', (tester) async {
      final device = TestDevice()..visits = 0;
      await open(tester, updating(updates['current']!()), device: device);
      expect(texts(tester), containsAllInOrder(['Servidor', 'Versão de 23 de dezembro', 'Procurar de novo', 'App']));
      await press(tester, nativeWords.openStore);
      expect(device.visits, 1);
      expect(toast(tester), isEmpty);
    });

    testWidgets('has the version of the server over the edge of its card', (tester) async {
      for (final size in [phone, three]) {
        await open(tester, updating(updates['current']!()), size: size, device: TestDevice()..visits = 0);
        // The last letter, and not the box that the text is in.
        final words = find.descendant(of: find.byType(UpdateScreen), matching: find.textContaining('Versão de 23'));
        final text = tester.renderObject<RenderParagraph>(find.descendant(of: words, matching: find.byType(RichText)));
        final last = text.getBoxesForSelection(
          TextSelection(baseOffset: 0, extentOffset: text.text.toPlainText().length),
        );
        final end = text.localToGlobal(Offset(last.last.right, 0)).dx;
        expect(end, moreOrLessEquals(tester.getRect(find.byKey(const ValueKey('the card'))).right, epsilon: 6));
      }
    });

    testWidgets('says so when the store does not open', (tester) async {
      final device = TestDevice()
        ..visits = 0
        ..hasStore = false;
      await open(tester, updating(updates['current']!()), device: device);
      await press(tester, nativeWords.openStore);
      expect(toast(tester), nativeWords.storeShut);
    });

    testWidgets('is not told of where it comes from no store', (tester) async {
      await openOn(tester, 'current');
      expect(find.text(nativeWords.openStore), findsNothing);
      expect(find.text(nativeWords.updateServer), findsNothing);
      expect(texts(tester), contains('Versão de 23 de dezembro'));
    });
  });

  testWidgets('nothing is cut at 200% text, at any width', (tester) async {
    for (final size in [phone, halves, side, three]) {
      for (final name in updates.keys) {
        for (final device in [TestDevice(), TestDevice()..visits = 0]) {
          await open(tester, updating(updates[name]!()), size: size, textScale: 2, device: device);
          expect(tester.takeException(), isNull, reason: '$name $size, from a store: ${device.visits != null}');
        }
      }
    }
  });
}
