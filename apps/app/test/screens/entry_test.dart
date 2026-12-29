import 'package:app/app.dart';
import 'package:app/platform/device.dart';
import 'package:app/routes/history_memory.dart';
import 'package:app/shell/shell.dart';
import 'package:app/theme/theme.dart';
import 'package:app/ui/card.dart';
import 'package:app/ui/toast.dart';
import 'package:app/words/words.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart';

/// How a device gets in, as the owner reads it: `entry.test.tsx`. What the service answers at the door, and what the
/// client makes of it, is tested in `packages/foldbots_client`: here the client says it.

const _name = 'Chrome no Android';
const _trail = 'Ajustes › Aparelhos › Adicionar aparelho';
const _command = '~/.foldbots/foldbots-central pair';
const _lost = 'A mensagem que você ainda não tinha enviado se perdeu.';

ClientState _at(Entry? entry, {ConnectionStatus status = ConnectionStatus.offline}) =>
    ClientState(status: status, entry: entry);

EntryBarred _barred(EntryRefusal why, {bool lostText = false, bool? others}) =>
    EntryBarred(BarredByService(why), lostText: lostText, others: others);

typedef _Said = ({String head, String says, String? hint, String? way, String? otherwise, String? button});

const _notPaired = (
  head: 'Primeira vez aqui',
  says: 'Este aparelho ainda não entrou.',
  hint: 'Para entrar, ele precisa de um link feito em um aparelho que já está dentro.',
  way: 'No outro aparelho, abra o FoldBots e toque em',
  otherwise: null,
  button: null,
);
const _over = (
  head: 'Link encerrado',
  says: 'Este link não vale mais.',
  hint: 'Cada link vale por 5 minutos.',
  way: 'Faça outro em um aparelho que já entrou.',
  otherwise: 'Se nenhum entrou ainda, use o comando no computador.',
  button: null,
);

final Map<String, (ClientState, _Said)> _sayings = {
  'that the device was never let in': (_at(_barred(EntryRefusalKnown.notPaired)), _notPaired),
  'that it was not let in, for a reason of a later version': (
    _at(_barred(EntryRefusal.fromJson('aReasonOfLater'))),
    _notPaired,
  ),
  'that the device was removed': (
    _at(_barred(EntryRefusalKnown.deviceRemoved)),
    (
      head: 'Aparelho removido',
      says: 'Este aparelho foi removido.',
      hint: 'As conversas continuam guardadas no computador do FoldBots.',
      way: 'Se outro aparelho ainda está dentro, faça um link nele',
      otherwise: null,
      button: null,
    ),
  ),
  'that the device was removed, by another that is in': (
    _at(_barred(EntryRefusalKnown.deviceRemoved, others: true)),
    (
      head: 'Aparelho removido',
      says: 'Este aparelho foi removido.',
      hint: 'As conversas saíram daqui e continuam nos outros aparelhos.',
      way: 'Para voltar, faça um link em um aparelho que já entrou',
      otherwise: null,
      button: null,
    ),
  ),
  'that the device went too long without use': (
    _at(_barred(EntryRefusalKnown.deviceExpired)),
    (
      head: 'Muito tempo sem uso',
      says: 'Este aparelho ficou 90 dias parado.',
      hint: 'Por segurança, ele precisa entrar de novo.',
      way: 'Se outro aparelho ainda está dentro, faça um link nele',
      otherwise: null,
      button: null,
    ),
  ),
  'that the link was not needed': (
    _at(const EntryAlreadyIn()),
    (
      head: 'Tudo certo',
      says: 'Este aparelho já estava dentro.',
      hint: null,
      way: null,
      otherwise: null,
      button: 'Abrir o FoldBots',
    ),
  ),
  'that the service does not know a link that is whole': (_at(_barred(EntryRefusalKnown.linkUnknown)), _over),
  'that the link is over': (_at(_barred(EntryRefusalKnown.linkExpired)), _over),
  'that a link that is not whole is not one': (
    _at(const EntryBarred(BarredHere.linkCut, lostText: false, others: null)),
    (
      head: 'Link incompleto',
      says: 'Este link não está inteiro.',
      hint: 'Copie o link de novo, do começo ao fim, e abra aqui.',
      way: 'Se não der, faça outro em um aparelho que já entrou.',
      otherwise: 'Se nenhum entrou ainda, use o comando no computador.',
      button: null,
    ),
  ),
  'that the link was used, and what to do when it was by another': (
    _at(_barred(EntryRefusalKnown.linkUsed)),
    (
      head: 'Link já usado',
      says: 'Outro aparelho já entrou com este link.',
      hint: 'Cada link serve para um aparelho só. Se não foi você, abra Aparelhos e remova o que não reconhecer.',
      way: 'Para este entrar, faça outro link em um aparelho que já entrou.',
      otherwise: 'Se nenhum dos seus entrou ainda, use o comando no computador.',
      button: null,
    ),
  ),
  'that there are too many devices': (
    _at(_barred(EntryRefusalKnown.tooManyDevices)),
    (
      head: 'Sem lugar',
      says: 'Já são 32 aparelhos, o máximo.',
      hint: 'Em um aparelho que já entrou, abra Aparelhos e remova um que você não usa mais. Depois tente aqui.',
      way: null,
      otherwise: null,
      button: 'Tentar de novo',
    ),
  ),
  'that there were too many tries': (
    _at(_barred(EntryRefusalKnown.tooManyAttempts)),
    (
      head: 'Um minuto de pausa',
      says: 'Foram muitas tentativas seguidas.',
      hint: 'Espere o minuto acabar e tente de novo com o mesmo link.',
      way: null,
      otherwise: null,
      button: 'Tentar de novo em 1:00',
    ),
  ),
  'that the service did not understand': (
    _at(_barred(EntryRefusalKnown.invalid)),
    (
      head: 'Não deu para entrar',
      says: 'O serviço não entendeu o pedido deste aparelho.',
      hint: 'Recarregue a página e abra um link novo.',
      way: 'Faça outro em um aparelho que já entrou.',
      otherwise: 'Se nenhum entrou ainda, use o comando no computador.',
      button: null,
    ),
  ),
  'that the browser keeps nothing': (
    _at(const EntryBarred(BarredHere.notKept, lostText: false, others: null)),
    (
      head: 'Não deu para entrar',
      says: 'Este navegador não guardou o que identifica este aparelho.',
      hint: 'Sem isso ele não entra. Se a janela é anônima, use uma comum. Se não é, permita que este endereço guarde dados. Depois recarregue a página, ou abra de novo o link.',
      way: null,
      otherwise: null,
      button: null,
    ),
  ),
  'that no service answers': (
    _at(null),
    (
      head: 'Sem contato',
      says: 'O computador do FoldBots não respondeu.',
      hint: 'Veja se ele está ligado e se o Tailscale está ativo neste aparelho.',
      way: null,
      otherwise: null,
      button: 'Tentar agora',
    ),
  ),
};

/// The whole of what a [Text] of the app shows is [text], whatever its pieces are.
Finder _says(String text) => find.textContaining(text, findRichText: true);

/// What the focus is on says [text].
void _expectFocusOn(WidgetTester tester, String text) {
  final focus = FocusManager.instance.primaryFocus!.context!;
  expect(find.descendant(of: find.byElementPredicate((e) => e == focus), matching: find.text(text)), findsOneWidget);
}

void main() {
  setUpAll(loadFonts);

  final field = find.byType(EditableText);
  String written(WidgetTester tester) => tester.widget<EditableText>(field).controller.text;
  Finder button(String says) => find.bySemanticsLabel(says);
  bool commandIsOpen() => find.text(_command).evaluate().isNotEmpty;

  group('the page says', () {
    for (final MapEntry(key: what, value: (state, said)) in _sayings.entries) {
      testWidgets(what, (tester) async {
        await showApp(tester, client: FakeClient(state));
        expect(find.text('FoldBots'), findsOneWidget);
        expect(find.text(said.head), findsOneWidget);
        // Its sentence takes the focus, so that a screen reader reads it.
        _expectFocusOn(tester, said.says);
        for (final text in [said.hint, said.way, said.otherwise].nonNulls) {
          expect(_says(text), findsOneWidget, reason: text);
        }
        final hasWay = said.way != null;
        expect(find.text(_trail, findRichText: true), hasWay ? findsOneWidget : findsNothing);
        expect(
          find.bySemanticsLabel(RegExp('^Nenhum aparelho ')),
          hasWay ? findsOneWidget : findsNothing,
          reason: 'the way in with no other device',
        );
        if (said.button case final says?) expect(button(says), findsOneWidget);
      });
    }

    testWidgets('that the link was used, as something wrong', (tester) async {
      await showApp(tester, client: FakeClient(_at(_barred(EntryRefusalKnown.linkUsed))));
      expect(tester.widget<PaperCard>(find.byType(PaperCard)).wrong, isTrue);
    });

    testWidgets('the command of the computer at once to who comes for the first time, and folded to the others', (
      tester,
    ) async {
      final client = FakeClient(_at(_barred(EntryRefusalKnown.notPaired)));
      await showApp(tester, client: client);
      expect((commandIsOpen(), find.text('Nenhum aparelho entrou ainda?').evaluate().length), (true, 1));
      client.put(_at(const EntryBarred(BarredHere.linkCut, lostText: false, others: null)));
      await tester.pumpAndSettle();
      expect((commandIsOpen(), find.text('Nenhum aparelho por perto?').evaluate().length), (false, 1));
      expect(
        tester.getSemantics(button('Nenhum aparelho por perto?')),
        isSemantics(isButton: true, hasExpandedState: true, isExpanded: false),
      );
      await tester.tap(find.text('Nenhum aparelho por perto?'));
      await tester.pumpAndSettle();
      expect(commandIsOpen(), isTrue);
    });

    testWidgets('both ways back to a device that finds itself out, which may have been the last', (tester) async {
      final client = FakeClient();
      for (final why in [EntryRefusalKnown.deviceRemoved, EntryRefusalKnown.deviceExpired]) {
        client.put(_at(_barred(why)));
        await showApp(tester, client: client);
        expect(find.text('Se outro aparelho ainda está dentro, faça um link nele'), findsOneWidget);
        expect(find.text('Nenhum aparelho por perto?'), findsOneWidget);
        expect(commandIsOpen(), isTrue, reason: '$why');
      }
    });

    testWidgets('nothing of the space from the very frame that a device is out', (tester) async {
      final client = FakeClient(space([bot('Bento')]));
      final history = await showApp(tester, client: client, at: '#/c/talk-Bento');
      Toaster.of(tester.element(find.byType(Shell))).say('Bento foi pausado.');
      await tester.pump();
      expect(find.text('Bento foi pausado.'), findsOneWidget);
      client.put(_at(_barred(EntryRefusalKnown.deviceRemoved)));
      expect(history.hash, '#/');
      await tester.pump();
      expect(find.textContaining('Bento'), findsNothing);
      // One that begins there has no address of the space either.
      await tester.pumpWidget(const SizedBox());
      expect((await showApp(tester, client: client, at: '#/c/talk-Bento')).hash, '#/');
    });

    testWidgets('only the command to the last device, which nobody can let in', (tester) async {
      await showApp(tester, client: FakeClient(_at(_barred(EntryRefusalKnown.deviceRemoved, others: false))));
      expect(find.text('Para voltar, rode este comando no computador onde o FoldBots está instalado.'), findsOneWidget);
      expect(commandIsOpen(), isTrue);
      expect(find.text(_trail, findRichText: true), findsNothing);
      expect(find.textContaining('Nenhum aparelho'), findsNothing);
    });

    test('nothing about one way in as the only one', () {
      final refused = [
        for (final why in EntryRefusalKnown.values) t.entry.refused(why),
        t.entry.refusedLinkCut,
        t.entry.refusedNotKept,
      ];
      expect(refused, hasLength(11));
      for (final sentence in [
        for (final each in refused) ...[each.says, each.way ?? ''],
      ]) {
        expect(sentence, isNot(matches(RegExp(r'foldbots-|\b(só|somente|apenas)\b', caseSensitive: false))));
      }
    });

    testWidgets('that it copied the command', (tester) async {
      final copied = <Object?>[];
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.setData') copied.add((call.arguments as Map<Object?, Object?>)['text']);
        return null;
      });
      await showApp(tester, client: FakeClient(_at(_barred(EntryRefusalKnown.notPaired))));
      await tester.ensureVisible(button('Copiar'));
      await tester.tap(button('Copiar'));
      await tester.pump();
      expect(copied, [_command]);
      expect(find.text('Comando copiado'), findsOneWidget);
      await tester.pump(const Duration(seconds: 4));
    });
  });

  group('a device that opens a link', () {
    FakeClient naming() => FakeClient(_at(const EntryNaming(_name), status: ConnectionStatus.connecting));

    testWidgets('is asked for its name first, and says by which it came in once the space is there', (tester) async {
      final client = naming();
      await showApp(tester, client: client);
      _expectFocusOn(tester, 'Que nome este aparelho vai ter?');
      expect(written(tester), _name);
      expect(client.state.entry, isA<EntryNaming>());
      await tester.enterText(field, 'Celular da Lia');
      await tester.testTextInput.receiveAction(TextInputAction.go);
      await tester.pumpAndSettle();
      expect((client.state.entry! as EntryPairing).name, 'Celular da Lia');
      client.put(_at(const EntryPaired('Celular da Lia'), status: ConnectionStatus.connecting));
      await tester.pumpAndSettle();
      expect(button('Entrando'), findsOneWidget, reason: 'the space is not there yet');
      client.put(space([bot('Bento')]).copyWith(entry: (const EntryPaired('Celular da Lia'),)));
      await tester.pumpAndSettle();
      expect(find.text('Oficina'), findsOneWidget);
      expect(find.text('Pronto. Este aparelho entrou como \u2068Celular da Lia\u2069.'), findsOneWidget);
      await tester.pump(const Duration(seconds: 4));
    });

    testWidgets('says so too when the space came after the client had stopped saying it', (tester) async {
      final client = naming();
      await showApp(tester, client: client);
      client.put(_at(const EntryPaired('Celular da Lia'), status: ConnectionStatus.connecting));
      await tester.pumpAndSettle();
      client.put(_at(null, status: ConnectionStatus.connecting));
      await tester.pumpAndSettle();
      client.put(space([bot('Bento')]));
      await tester.pumpAndSettle();
      expect(find.text('Pronto. Este aparelho entrou como \u2068Celular da Lia\u2069.'), findsOneWidget);
      await tester.pump(const Duration(seconds: 4));
    });

    testWidgets('and says nothing of it to a device that was in', (tester) async {
      final client = FakeClient(_at(null, status: ConnectionStatus.connecting));
      await showApp(tester, client: client);
      client.put(space([bot('Bento')]));
      await tester.pumpAndSettle();
      expect(find.textContaining('Pronto.'), findsNothing);
    });

    testWidgets('needs a name', (tester) async {
      final client = naming();
      await showApp(tester, client: client);
      await tester.enterText(field, '   ');
      FocusManager.instance.primaryFocus!.unfocus();
      await tester.pump();
      await tester.tap(button('Entrar'));
      await tester.pumpAndSettle();
      expect(find.text('Escreva um nome para continuar.'), findsOneWidget);
      expect(tester.widget<EditableText>(field).focusNode.hasPrimaryFocus, isTrue);
      final said = tester.getSemantics(field).getSemanticsData();
      expect(said.validationResult, SemanticsValidationResult.invalid);
      expect((said.label, said.hint), ('Nome deste aparelho', 'Escreva um nome para continuar.'));
      expect(client.state.entry, isA<EntryNaming>());
    });

    testWidgets('has its field called by what it is for', (tester) async {
      await showApp(tester, client: naming());
      final said = tester.getSemantics(field).getSemanticsData();
      expect(
        (said.label, said.hint, said.value),
        ('Nome deste aparelho', 'Com ele, você reconhece este aparelho na lista.', _name),
      );
      expect(find.bySemanticsLabel(RegExp('Com ele, você reconhece este aparelho na lista')), findsOneWidget);
      expect(said.flagsCollection.isTextField, isTrue);
    });

    testWidgets('has a name of 40 at most, as the service counts', (tester) async {
      await showApp(tester, client: naming());
      await tester.enterText(field, 'a' * 60);
      expect(written(tester), 'a' * 40);
      // One letter for the service, and two for Dart.
      await tester.enterText(field, '🌵' * 60);
      expect(written(tester), '🌵' * 40);
    });

    testWidgets('puts the caret where the owner presses', (tester) async {
      await showApp(tester, client: naming());
      await tester.tapAt(tester.getTopLeft(field) + const Offset(2, 10));
      await tester.pumpAndSettle();
      final text = tester.widget<EditableText>(field);
      expect((text.focusNode.hasFocus, text.controller.selection.baseOffset), (true, 0));
    });

    testWidgets('says that it is entering, and asks once', (tester) async {
      final client = naming();
      await showApp(tester, client: client);
      await tester.tap(button('Entrar'));
      await tester.pumpAndSettle();
      expect(tester.getSemantics(button('Entrando')), isSemantics(isButton: true, isEnabled: false));
      expect(tester.widget<EditableText>(field).readOnly, isTrue);
      final entering = client.state.entry;
      await tester.tap(button('Entrando'));
      await tester.pumpAndSettle();
      expect(find.text('Escreva um nome para continuar.'), findsNothing);
      expect(client.state.entry, same(entering));
    });

    testWidgets('finds nothing wrong when it is pressed twice before it is drawn again', (tester) async {
      final client = naming();
      await showApp(tester, client: client);
      await tester.tap(button('Entrar'));
      await tester.tap(button('Entrar'));
      await tester.pumpAndSettle();
      expect(client.state.entry, isA<EntryPairing>());
      expect(find.text('Escreva um nome para continuar.'), findsNothing);
    });

    testWidgets('keeps the field in view over the keyboard of a phone', (tester) async {
      await showApp(tester, client: naming(), size: const Size(320, 568));
      await tester.showKeyboard(field);
      tester.view.viewInsets = const FakeViewPadding(bottom: 300);
      await tester.pumpAndSettle();
      expect(tester.getRect(field).bottom, lessThan(568 - 300));
    });

    testWidgets('opens the app when it was in already, once the owner says so', (tester) async {
      final client = FakeClient(_at(const EntryAlreadyIn()));
      await showApp(tester, client: client);
      await tester.tap(button('Abrir o FoldBots'));
      await tester.pumpAndSettle();
      expect(client.state.entry, isNull);
    });

    testWidgets('and does not open it before, though the space is there', (tester) async {
      final client = FakeClient(space([bot('Bento')]).copyWith(entry: (const EntryAlreadyIn(),)));
      await showApp(tester, client: client);
      expect(find.text('Este aparelho já estava dentro.'), findsOneWidget);
      await tester.tap(button('Abrir o FoldBots'));
      await tester.pumpAndSettle();
      expect(find.text('Oficina'), findsOneWidget);
    });

    testWidgets('tries again with the same link once there is room', (tester) async {
      final client = FakeClient(_at(_barred(EntryRefusalKnown.tooManyDevices)));
      await showApp(tester, client: client);
      await tester.tap(button('Tentar de novo'));
      expect(client.triesAgain, 1);
    });

    testWidgets('waits a minute after too many tries, and says how long is left', (tester) async {
      final client = FakeClient(_at(_barred(EntryRefusalKnown.tooManyAttempts)));
      await showApp(tester, client: client);
      Future<void> pass(int seconds) async {
        client.tick(seconds * 1000);
        await tester.pump(const Duration(milliseconds: 250));
        await tester.pump();
      }

      await pass(18);
      final waiting = button('Tentar de novo em 0:42');
      expect(tester.getSemantics(waiting), isSemantics(isButton: true, isEnabled: false));
      await tester.tap(waiting);
      expect(client.triesAgain, 0);
      await pass(42);
      await tester.tap(button('Tentar de novo'));
      expect(client.triesAgain, 1);
    });

    testWidgets('keeps the focus on the button through that minute, and tries with Enter after it', (tester) async {
      final client = FakeClient(_at(_barred(EntryRefusalKnown.tooManyAttempts)));
      await showApp(tester, client: client);
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pump();
      _expectFocusOn(tester, 'Tentar de novo em 1:00');
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      expect(client.triesAgain, 0);
      client.tick(60 * 1000);
      await tester.pump(const Duration(milliseconds: 250));
      await tester.pump();
      _expectFocusOn(tester, 'Tentar de novo');
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      expect(client.triesAgain, 1);
    });

    testWidgets('tries at once when the owner asks, with no service', (tester) async {
      final client = FakeClient(_at(null));
      await showApp(tester, client: client);
      expect(find.text('Tentando'), findsOneWidget);
      await tester.tap(button('Tentar agora'));
      expect(client.triesAgain, 1);
    });
  });

  group('a device removed with its page open', () {
    testWidgets('keeps nothing of the space on screen nor in the address', (tester) async {
      final client = FakeClient(space([bot('Musgo')]));
      final history = await showApp(tester, client: client, at: '#/c/talk-Musgo');
      expect(_says('Musgo'), findsWidgets);
      final entries = history.length;
      client.put(_at(_barred(EntryRefusalKnown.deviceRemoved)));
      await tester.pumpAndSettle();
      _expectFocusOn(tester, 'Este aparelho foi removido.');
      expect((history.hash, history.length), ('#/', entries), reason: 'the back button does not lead to it');
      for (final text in ['Musgo', 'Oficina', _lost]) {
        expect(_says(text), findsNothing, reason: text);
      }
    });

    testWidgets('nor what the app was saying in passing', (tester) async {
      final client = FakeClient(space([bot('Musgo')]));
      await showApp(tester, client: client);
      await tester.tap(button(t.places.label));
      await tester.pumpAndSettle();
      await tester.tap(button(t.places.library));
      await tester.pump();
      expect(find.text(t.places.notYet(t.places.library)), findsOneWidget);
      client.put(_at(_barred(EntryRefusalKnown.deviceRemoved)));
      await tester.pumpAndSettle();
      expect(find.text(t.places.notYet(t.places.library)), findsNothing);
    });

    testWidgets('says that a text that was not sent was lost', (tester) async {
      await showApp(tester, client: FakeClient(_at(_barred(EntryRefusalKnown.deviceRemoved, lostText: true))));
      expect(_says(_lost), findsOneWidget);
    });
  });

  group('before there is anything to show', () {
    testWidgets('it says that it is connecting', (tester) async {
      await showApp(tester, client: FakeClient(_at(null, status: ConnectionStatus.connecting)));
      expect(find.text('Conectando ao FoldBots…'), findsOneWidget);
    });

    testWidgets('it says when the service has no room for one more connection', (tester) async {
      await showApp(tester, client: FakeClient(_at(null).copyWith(closed: (CloseReasonKnown.tooManyConnections,))));
      expect(find.text(t.app.tooManyConnections), findsOneWidget);
    });

    testWidgets('an app too old for the service offers to run anew, at once', (tester) async {
      final device = _Browser();
      final client = FakeClient(_at(null, status: ConnectionStatus.outdated));
      resize(tester, phone);
      await tester.pumpWidget(FoldBotsApp(client: client, history: MemoryHistory('#/'), device: device));
      expect(find.text(t.app.outdated), findsOneWidget);
      await tester.tap(button('Recarregar'));
      expect(device.reloads, 1);
    });

    testWidgets('and offers nothing where it cannot', (tester) async {
      await showApp(tester, client: FakeClient(_at(null, status: ConnectionStatus.outdated)));
      expect(find.text(t.app.outdated), findsOneWidget);
      expect(find.text('Recarregar'), findsNothing);
    });
  });

  testWidgets('everything of the door fits at every width, with the largest text too', (tester) async {
    final states = [
      for (final (state, _) in _sayings.values) state,
      _at(const EntryNaming(_name)),
      _at(const EntryPairing(_name)),
      _at(_barred(EntryRefusalKnown.deviceRemoved, others: false, lostText: true)),
      _at(null, status: ConnectionStatus.outdated),
    ];
    for (final size in [const Size(320, 568), phone, halves, side, three]) {
      for (final (i, state) in states.indexed) {
        for (final scale in [1.0, 2.0]) {
          await tester.pumpWidget(const SizedBox());
          await showApp(tester, client: FakeClient(state), size: size, textScale: scale);
          expect(tester.takeException(), isNull, reason: 'state $i at $size, text x$scale');
        }
      }
    }
  });

  testWidgets('an event that the door does not show rebuilds nothing', (tester) async {
    final client = FakeClient(_at(_barred(EntryRefusalKnown.notPaired)));
    await showApp(tester, client: client);
    final rebuilt = await rebuiltBy(tester, () => client.change((state) => state.copyWith(spaceFull: (false,))));
    expect(rebuilt, isEmpty);
  });

  testWidgets('a second that passes rebuilds only the button that says it', (tester) async {
    final client = FakeClient(_at(_barred(EntryRefusalKnown.tooManyAttempts)));
    await showApp(tester, client: client);
    client.tick(1000);
    final rebuilt = await rebuiltBy(tester, () {});
    await tester.pump(const Duration(milliseconds: 250));
    expect(rebuilt, isEmpty, reason: 'the clock of the client tells nobody');
    final after = await rebuiltBy(tester, () {});
    expect(outside(after, find.byType(Text)), isEmpty);
    expect(button('Tentar de novo em 0:59'), findsOneWidget);
  });
}

/// One that can run the page anew.
final class _Browser implements ThisDevice {
  int reloads = 0;
  @override
  String? read(String key) => null;
  @override
  String? stored(String key) => null;
  @override
  void keep(String key, String value) {}
  @override
  void forget(String key, {String? ifIs}) {}
  @override
  Future<void> get written => Future.value();
  @override
  void holdLeaving(bool holds) {}
  @override
  void onKeptElsewhere(void Function() changed) {}
  @override
  void showTheme(FoldTheme theme) {}
  @override
  void open(String address) {}
  @override
  Null get openStore => null;
  @override
  void note(String key, String value) {}
  @override
  String? takeNote(String key) => null;
  @override
  void Function()? get reload =>
      () => reloads++;
}
