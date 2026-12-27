import 'package:app/routes/history_memory.dart';
import 'package:app/routes/route.dart';
import 'package:app/routes/router.dart';
import 'package:app/screens/devices/device_row.dart';
import 'package:app/screens/devices/devices_screen.dart';
import 'package:app/screens/devices/lines.dart';
import 'package:app/screens/devices/removing.dart';
import 'package:app/screens/settings/settings_screen.dart';
import 'package:app/ui/asking.dart';
import 'package:app/ui/card.dart';
import 'package:app/ui/page_buttons.dart';
import 'package:app/ui/press.dart';
import 'package:app/ui/still.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart';
import 'devices_kit.dart';

/// The owner's devices, as `devices.test.tsx` holds them for the React app: the list in both orders, a removal, and what
/// it leaves to look at.
void main() {
  standStill();
  setUpAll(loadFonts);

  late FakeClient client;
  late MemoryHistory history;

  Future<void> open(
    WidgetTester tester, {
    String set = 'four',
    List<Device>? devices,
    String me = 'cel',
    Size size = phone,
    TestDevice? device,
    double textScale = 1,
    ClientState Function(ClientState state)? and,
  }) async {
    final state = withDevices(devices ?? devicesOf(set), me: me);
    client = FakeClient(and == null ? state : and(state));
    history = await showApp(
      tester,
      client: client,
      size: size,
      at: FixedRoute.devices.hash,
      device: device,
      textScale: textScale,
    );
  }

  Finder row(String key) => find.byKey(ValueKey(deviceId(key)));
  Finder rowButton(String key) => find.descendant(of: row(key), matching: find.byType(Press)).first;
  Finder within(Finder place, String text) => find.descendant(of: place, matching: says(text));
  Finder buttonOf(Finder text) => find.ancestor(of: text, matching: find.byType(Press)).first;
  List<String> names(WidgetTester tester) => [
    for (final element in find.byType(DeviceRow).evaluate())
      textsIn(find.descendant(of: find.byWidget(element.widget), matching: find.byType(DeviceName))).single,
  ];
  String line(String key) => textsIn(find.descendant(of: row(key), matching: find.byType(DeviceHint))).single;
  List<String> end(String key) => textsIn(find.descendant(of: row(key), matching: find.byType(DeviceEnd)));
  FocusNode? focus() => FocusManager.instance.primaryFocus;
  bool hasFocus(Finder finder) => finder.evaluate().any((element) {
    var found = false;
    focus()?.context?.visitAncestorElements((each) => !(found = each == element));
    return found;
  });
  final card = find.byType(PaperCard);

  /// Opens a device and presses twice, as the owner does it.
  Future<void> remove(WidgetTester tester, String key, {bool ofThis = false}) async {
    final of = ofThis ? ' este aparelho' : '';
    await tester.ensureVisible(rowButton(key));
    await tester.pump();
    await press(tester, rowButton(key));
    await tester.ensureVisible(within(row(key), 'Remover$of'));
    await tester.pump();
    await press(tester, within(row(key), 'Remover$of'));
    await askedLongEnough(tester);
    await press(tester, within(row(key), 'Confirmar: remover$of'));
  }

  group('the devices', () {
    testWidgets('come by last use, this one first, each with who let it in and when', (tester) async {
      await open(tester);
      expect(says('4 podem abrir o FoldBots'), findsOneWidget);
      expect(names(tester), ['Celular', 'Computador', 'Notebook', 'Tablet da cozinha']);
      expect(end('cel'), ['Este aparelho', 'em uso agora']);
      expect(end('kitchen'), ['visto ontem']);
      expect(line('cel'), 'Por Notebook, 23 nov');
      expect(line('pc'), 'Entrou em 21 nov');
    });

    testWidgets('stand under who let them in when the owner says so, and this device remembers it', (tester) async {
      final device = TestDevice();
      await open(tester, set: 'twelve', device: device);
      bool? chosen(String says_) => tester.widget<Press>(buttonOf(says(says_))).selected;
      expect([chosen('Usados há pouco'), chosen('Quem deixou entrar')], [true, false]);
      await press(tester, says('Quem deixou entrar'));
      expect(names(tester), [
        ...['Computador', 'Notebook', 'Celular', 'Celular antigo', 'Tablet da cozinha', 'TV da sala'],
        ...['Computador do escritório', 'Notebook do escritório', 'Celular do escritório', 'Tablet da mostra'],
        ...['Celular reserva da equipe de montagem', 'Monitor da recepção'],
      ]);
      expect(
        [for (final each in tester.widgetList<DeviceRow>(find.byType(DeviceRow))) each.place.level],
        [0, 1, 2, 3, 1, 1, 0, 1, 2, 3, 3, 2],
      );
      // The line on screen says who; to a screen reader, the words do.
      expect(line('cel'), 'Entrou em 23 nov');
      expect(tester.getSemantics(rowButton('cel')).label, contains(', por \u2068Notebook\u2069'));
      expect(device.kept['foldbots.deviceOrder'], 'author');
      await tester.pumpWidget(const SizedBox());
      await open(tester, set: 'twelve', device: device);
      expect(chosen('Quem deixou entrar'), isTrue);
      expect(names(tester).first, 'Computador');
    });

    testWidgets('stop moving right at the fifth in a chain, which says in words who let it in', (tester) async {
      await open(tester, set: 'deep');
      await press(tester, says('Quem deixou entrar'));
      final [fourth, fifth] = [
        for (final key in ['show', 'spare']) tester.widget<DeviceRow>(row(key)).place,
      ];
      expect([fourth.level, fifth.level], [3, 3]);
      expect([fourth.drawn, fifth.drawn], [true, false]);
      expect(line('spare'), startsWith('Por Tablet da mostra, '));
      expect(find.descendant(of: row('show'), matching: find.byType(TreeLines)), findsWidgets);
    });

    testWidgets('are one device alone, with what to do about it', (tester) async {
      await open(tester, set: 'one', me: 'pc');
      expect(says('Só este pode abrir o FoldBots'), findsOneWidget);
      expect(says('Adicione outro para usar o FoldBots nele também.'), findsOneWidget);
      expect(says('Quem deixou entrar'), findsNothing);
    });

    testWidgets('open one at a time, in their place', (tester) async {
      await open(tester);
      final facts = find.byType(DeviceFacts);
      await press(tester, rowButton('pc'));
      expect(textsIn(facts), [
        ...['Quem deixou entrar', 'Nenhum dos atuais'],
        ...['Deixou entrar', 'Notebook, Tablet da cozinha'],
        ...['Entrou', '21 nov, 18:20'],
        ...['Visto por último', 'agora'],
      ]);
      expect(tester.widget<Press>(rowButton('pc')).expanded, isTrue);
      await press(tester, rowButton('cel'));
      expect(facts, findsOneWidget);
      expect(textsIn(facts).take(2), ['Quem deixou entrar', 'Notebook']);
      await press(tester, rowButton('cel'));
      expect(facts, findsNothing);
    });

    testWidgets('are shown whole when they open past the foot of the list', (tester) async {
      await open(tester, set: 'twelve');
      final list = find.descendant(of: find.byType(DevicesScreen), matching: find.byType(Scrollable)).first;
      final footTop = tester.getRect(find.byType(MainButton)).top;
      await tester.drag(list, const Offset(0, -40));
      await tester.pump();
      final last = find.byType(DeviceRow).evaluate().map((e) => e.widget as DeviceRow).firstWhere((each) {
        final rect = tester.getRect(find.byWidget(each));
        return rect.bottom > footTop - 20 && rect.top < footTop - 20;
      });
      await press(tester, find.descendant(of: find.byWidget(last), matching: find.byType(Press)).first);
      final opened = tester.getRect(find.byKey(last.key!));
      expect(opened.bottom, lessThanOrEqualTo(footTop));
      expect(opened.top, greaterThanOrEqualTo(tester.getRect(list).top));
    });

    testWidgets('draws a name as text, whatever it holds, and names one that shows nothing', (tester) async {
      final [first, second, ...others] = devicesOf('four');
      await open(
        tester,
        devices: [
          aDevice('pc', name: '<img src=x onerror=alert(1)>\u202etnirp', added: (35, 18, 20)),
          aDevice('note', name: '\u200b\u2063'),
          ...others,
        ],
      );
      expect([first.name, second.name], ['Computador', 'Notebook']);
      expect(names(tester), contains('Aparelho sem nome'));
      expect(names(tester).where((name) => name.startsWith('<img src=x onerror=alert(1)>')), hasLength(1));
      expect(names(tester).join(), isNot(contains('\u202e')));
    });

    testWidgets('keep names in their own direction in every sentence', (tester) async {
      await open(tester, set: 'twelve', me: 'note');
      await press(tester, rowButton('officeCel'));
      expect(
        find.text('\u2068Tablet da mostra\u2069, \u2068Celular reserva da equipe de montagem\u2069'),
        findsOneWidget,
      );
      expect(find.textContaining('Por \u2068Notebook do escritório\u2069, 13\u00a0dez'), findsOneWidget);
    });

    testWidgets('are nowhere with a service that tells of none: the settings are', (tester) async {
      await open(tester, and: (state) => state.copyWith(devices: (null,)));
      await tester.pumpAndSettle();
      expect(find.byType(DevicesScreen), findsNothing);
      expect(find.byType(SettingsScreen), findsOneWidget);
    });

    testWidgets('lead to a link for another device, which is made then', (tester) async {
      await open(tester);
      expect(client.commandsOf<CommandMakeDeviceLink>(), isEmpty);
      await press(tester, says('Adicionar aparelho'));
      expect(history.hash, FixedRoute.addDevice.hash);
      expect(client.commandsOf<CommandMakeDeviceLink>(), hasLength(1));
    });
  });

  group('the removal of a device', () {
    for (final (key, effect) in [
      ('kitchen', 'O acesso acaba na hora.'),
      ('pc', 'O acesso acaba na hora. Os 2 que entraram por ele continuam dentro. Em seguida, você decide um por um.'),
      ('note', 'O acesso acaba na hora. Este aparelho entrou por ele e continua dentro.'),
      ('cel', 'Você sai do FoldBots neste aparelho, na hora. Para voltar, ele vai precisar de um link novo.'),
    ]) {
      testWidgets('says what $key takes with it before the first press', (tester) async {
        await open(tester);
        await press(tester, rowButton(key));
        expect(within(row(key), effect), findsOneWidget);
      });
    }

    testWidgets('says of the last device that only the computer brings it back', (tester) async {
      await open(tester, set: 'one', me: 'pc');
      await press(tester, rowButton('pc'));
      expect(says('É o único aparelho dentro. Se ele sair, a volta é só com o comando no computador.'), findsOneWidget);
      expect(says('Remover este aparelho'), findsOneWidget);
    });

    for (final kind in [PointerDeviceKind.touch, PointerDeviceKind.mouse]) {
      testWidgets('takes two presses, and a nervous double tap is only the first, by ${kind.name}', (tester) async {
        await open(tester);
        await press(tester, rowButton('kitchen'));
        await tester.tap(says('Remover'), kind: kind);
        await tester.pump(const Duration(milliseconds: 60));
        await tester.tap(says('Confirmar: remover'), kind: kind);
        await tester.pump();
        expect(end('kitchen'), ['Vai sair', 'visto ontem']);
        expect(client.commandsOf<RemoveDevice>(), isEmpty);
        await tester.pump(const Duration(milliseconds: 300));
        await tester.tap(says('Confirmar: remover'), kind: kind);
        await tester.pump();
        expect(client.commandsOf<RemoveDevice>(), isEmpty, reason: 'still within the half second');
        await askedLongEnough(tester);
        await press(tester, says('Confirmar: remover'), kind: kind);
        expect(client.commandsOf<RemoveDevice>().single.clientId, deviceId('kitchen'));
        expect(says('Removendo'), findsOneWidget);
        client.removes();
        await tester.pump();
        await tester.pump();
        expect(says('Tablet da cozinha saiu.'), findsOneWidget);
        expect(names(tester), ['Celular', 'Computador', 'Notebook']);
        // The button that had the focus went with its device, and Escape still goes back from the page.
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await hushed(tester);
        expect(history.hash, FixedRoute.settings.hash);
      });
    }

    testWidgets('does not take a held key as two presses', (tester) async {
      await open(tester);
      await press(tester, rowButton('kitchen'));
      focusIn(tester, buttonOf(says('Remover')));
      await tester.pump();
      await tester.sendKeyDownEvent(LogicalKeyboardKey.enter);
      await askedLongEnough(tester);
      for (var i = 0; i < 5; i++) {
        await tester.sendKeyRepeatEvent(LogicalKeyboardKey.enter);
      }
      await tester.sendKeyUpEvent(LogicalKeyboardKey.enter);
      expect(says('Confirmar: remover'), findsOneWidget);
      expect(client.commandsOf<RemoveDevice>(), isEmpty);
    });

    testWidgets('is taken back by the button, by Escape and by the other order, and the device stays open', (
      tester,
    ) async {
      await open(tester);
      await press(tester, rowButton('kitchen'));
      for (final takeBack in [
        () => press(tester, says('Cancelar')),
        () async {
          await tester.sendKeyEvent(LogicalKeyboardKey.escape);
          await tester.pump();
        },
      ]) {
        await press(tester, says('Remover'));
        expect(find.bySemanticsLabel('Toque de novo no mesmo botão para confirmar.'), findsOneWidget);
        await takeBack();
        expect(hasFocus(buttonOf(says('Remover'))), isTrue);
        expect(says('Cancelar'), findsNothing);
      }
      await press(tester, says('Remover'));
      await press(tester, says('Quem deixou entrar').first);
      expect(within(row('kitchen'), 'Remover'), findsOneWidget);
      expect(says('Cancelar'), findsNothing);
      expect(client.commandsOf<RemoveDevice>(), isEmpty);
    });

    testWidgets('shows what takes it back, whole, when that comes past the foot of the list', (tester) async {
      await open(tester, size: const Size(390, 560));
      await press(tester, rowButton('kitchen'));
      await press(tester, says('Remover'));
      final footTop = tester.getRect(find.byType(MainButton)).top;
      expect(tester.getRect(buttonOf(says('Cancelar'))).bottom, lessThanOrEqualTo(footTop));
      // It came into place before the owner saw it there, so it is no move.
      await askedLongEnough(tester);
      await press(tester, says('Confirmar: remover'));
      expect(client.commandsOf<RemoveDevice>(), hasLength(1));
    });

    testWidgets('shows what takes it back, whole, for each of twelve devices on the smallest phone', (tester) async {
      await open(tester, set: 'twelve', size: const Size(320, 568));
      final view = find.descendant(of: find.byType(DevicesScreen), matching: find.byType(Scrollable));
      for (final device in client.devices) {
        final button = find.byKey(ValueKey(device.clientId));
        await tester.ensureVisible(button);
        await tester.pump();
        await tester.tap(find.descendant(of: button, matching: find.byType(Press)).first);
        await tester.pump();
        await tester.pump();
        await press(tester, says(RegExp(r'^Remover')).last);
        await tester.pump();
        final (cancel, list) = (tester.getRect(says('Cancelar')), tester.getRect(view.first));
        expect(cancel.top, greaterThanOrEqualTo(list.top), reason: device.name);
        expect(cancel.bottom, lessThanOrEqualTo(list.bottom), reason: device.name);
      }
    });

    testWidgets('says that nothing left when the service does not answer, and tries again', (tester) async {
      await open(tester);
      client.goesOffline();
      await tester.pump();
      await remove(tester, 'kitchen');
      expect(says('Nada foi removido. O computador do FoldBots não respondeu.'), findsOneWidget);
      expect(find.descendant(of: row('kitchen'), matching: find.byType(Trouble)), findsOneWidget);
      expect(names(tester), contains('Tablet da cozinha'));
      await press(tester, says('Tentar de novo: remover'));
      expect(find.byType(Trouble), findsNothing);
      expect(says('Confirmar: remover'), findsOneWidget);
    });

    testWidgets('that the service refuses says why, and it is forgotten once the owner looks at another', (
      tester,
    ) async {
      await open(tester);
      await remove(tester, 'kitchen');
      client.reject(client.idOf<RemoveDevice>(), CommandRejectionKnown.invalid);
      await tester.pump();
      expect(says('Nada foi removido. O serviço não aceitou o conteúdo.'), findsOneWidget);
      await press(tester, rowButton('pc'));
      await press(tester, rowButton('kitchen'));
      expect(find.byType(Trouble), findsNothing);
      expect(says('Remover'), findsOneWidget);
    });

    testWidgets('of this device asks as the others do, and says of which', (tester) async {
      await open(tester);
      await remove(tester, 'cel', ofThis: true);
      expect(client.commandsOf<RemoveDevice>().single.clientId, deviceId('cel'));
      expect(says('Removendo este aparelho'), findsOneWidget);
    });

    testWidgets('made on another device takes the row away, without a card or a word here', (tester) async {
      await open(tester);
      await press(tester, rowButton('pc'));
      client.leaves(deviceId('pc'));
      await tester.pump();
      await tester.pump();
      expect(names(tester), isNot(contains('Computador')));
      expect(card, findsNothing);
      expect(says(RegExp('.*saiu')), findsNothing);
    });
  });

  group('after a removal', () {
    testWidgets('shows whom the device had let in, away from the list, and asks nothing about them again once kept', (
      tester,
    ) async {
      await open(tester, set: 'twelve', me: 'note');
      await remove(tester, 'officeCel');
      client.removes();
      await tester.pump();
      await tester.pump();
      expect(within(card, '2 aparelhos entraram por Celular do escritório.'), findsOneWidget);
      expect(within(card, 'Celular do escritório saiu'), findsOneWidget);
      expect(within(card, 'Eles continuam dentro. Remova os que você não reconhecer.'), findsOneWidget);
      expect(hasFocus(card), isTrue);
      expect(tester.getRect(card).top, greaterThan(0), reason: 'the list goes back to its top');
      expect(says('Os outros'), findsOneWidget);
      for (final name in ['Tablet da mostra', 'Celular reserva da equipe de montagem']) {
        expect(within(card, name), findsOneWidget);
        expect(names(tester), isNot(contains(name)));
      }
      await tester.ensureVisible(says('Manter os 2'));
      await seenLongEnough(tester);
      await press(tester, says('Manter os 2'));
      expect(card, findsNothing);
      expect(names(tester), contains('Tablet da mostra'));
      expect(client.commandsOf<RemoveDevice>(), hasLength(1));
    });

    testWidgets('goes on from the card, one by one, to whom each had let in', (tester) async {
      await open(tester, set: 'twelve', me: 'note');
      await remove(tester, 'officeNote');
      client.removes();
      await tester.pump();
      await tester.pump();
      expect(within(card, '2 aparelhos entraram por Notebook do escritório.'), findsOneWidget);
      await tester.tap(find.bySemanticsLabel(RegExp('^Remover .*Celular do escritório')));
      await askedLongEnough(tester);
      await tester.tap(find.bySemanticsLabel(RegExp('^Confirmar .*Celular do escritório')));
      await tester.pump();
      client.removes();
      await tester.pump();
      await tester.pump();
      expect(within(card, '3 aparelhos entraram por quem você removeu.'), findsOneWidget);
      expect(within(card, '2 aparelhos saíram'), findsOneWidget);
      expect(
        [
          for (final text in textsIn(card))
            if (text.startsWith('Por ')) text.split(', ').first,
        ]..sort(),
        ['Por Celular do escritório', 'Por Celular do escritório', 'Por Notebook do escritório'],
      );
    });

    testWidgets('marks this device in the list, and never puts it in the card', (tester) async {
      await open(tester);
      await remove(tester, 'note');
      client.removes();
      await tester.pump();
      await tester.pump();
      expect(says('Notebook saiu.'), findsOneWidget);
      expect(card, findsNothing);
      expect(end('cel').first, 'Este aparelho');
      await hushed(tester);
    });

    testWidgets('says that nobody else is left when the last one in the card goes', (tester) async {
      await open(tester, set: 'twelve', me: 'office');
      await remove(tester, 'cel');
      client.removes();
      await tester.pump();
      await tester.pump();
      expect(within(card, '1 aparelho entrou por Celular.'), findsOneWidget);
      await tester.tap(find.bySemanticsLabel(RegExp('^Remover .*Celular antigo')));
      await askedLongEnough(tester);
      await tester.tap(find.bySemanticsLabel(RegExp('^Confirmar .*Celular antigo')));
      await tester.pump();
      client.removes();
      await tester.pump();
      await tester.pump();
      expect(card, findsNothing);
      expect(says('Celular antigo saiu. Ninguém mais entrou por quem você removeu.'), findsOneWidget);
      await hushed(tester);
    });

    testWidgets('says why one in the card did not leave, under it', (tester) async {
      await open(tester, set: 'twelve', me: 'note');
      await remove(tester, 'officeCel');
      client.removes();
      await tester.pump();
      client.goesOffline();
      await tester.pump();
      await tester.tap(find.bySemanticsLabel(RegExp('^Remover .*Tablet da mostra')));
      await askedLongEnough(tester);
      await tester.tap(find.bySemanticsLabel(RegExp('^Confirmar .*Tablet da mostra')));
      await tester.pump();
      expect(within(card, 'Nada foi removido. O computador do FoldBots não respondeu.'), findsOneWidget);
    });

    for (final scale in [1.0, 2.0]) {
      testWidgets('a name with no spaces keeps off the buttons in the card, and can be read, at ${scale}x', (
        tester,
      ) async {
        const long = 'ComputadorDaEquipeDeMontagemDaRecepcao';
        await open(
          tester,
          size: const Size(320, 568),
          textScale: scale,
          and: (state) => state.copyWith(
            devices: ([...devicesOf('twelve'), aDevice('long', name: long, by: 'officeCel')],),
          ),
        );
        await remove(tester, 'officeCel');
        client.removes();
        await tester.pump();
        await tester.pump();
        final buttons = find.descendant(of: card, matching: find.byType(RemoveButton));
        void apart() {
          final name = tester.getRect(within(card, long));
          expect(name.width, greaterThan(4 * 17 * scale));
          for (final box in buttons.evaluate().map((each) => each.renderObject! as RenderBox)) {
            expect((box.localToGlobal(Offset.zero) & box.size).overlaps(name), isFalse);
          }
        }

        apart();
        final button = find.descendant(of: buttons.last, matching: find.byType(AskPress));
        await tester.ensureVisible(button);
        await tester.pump();
        final wide = tester.getSize(button);
        await tester.tap(button);
        await tester.pump();
        apart();
        expect(tester.getSize(button), wide, reason: 'one that grows as it asks moves, and then asks for ever');
        await askedLongEnough(tester);
        await tester.tap(button);
        await tester.pump();
        expect(client.commandsOf<RemoveDevice>(), hasLength(2));
        expect(tester.takeException(), isNull);
      });
    }

    testWidgets('a card that grows later by no removal of this page leaves the focus where it is', (tester) async {
      await open(tester, set: 'twelve', me: 'note', size: const Size(390, 1600));
      await remove(tester, 'officeCel');
      client.removes();
      await tester.pump();
      await tester.pump();
      expect(hasFocus(card), isTrue);
      await press(tester, rowButton('kitchen'));
      Focus.of(tester.element(find.descendant(of: rowButton('kitchen'), matching: find.byType(Text)).first))
          .requestFocus();
      await tester.pump();
      expect(hasFocus(rowButton('kitchen')), isTrue);
      // Another tab of this browser removed one, and its note is of all of them.
      client.change(
        (state) => state.copyWith(
          removed: [
            ...state.removed,
            RemovedDevice(clientId: deviceId('gone'), name: 'Outro', letIn: [deviceId('tv')], looked: false),
          ],
        ),
      );
      await tester.pump();
      await tester.pump();
      expect(within(card, '2 aparelhos saíram'), findsOneWidget);
      expect(hasFocus(rowButton('kitchen')), isTrue);
    });

    testWidgets('a card that waited since before does not take the focus from the title', (tester) async {
      await open(
        tester,
        set: 'four',
        me: 'cel',
        and: (state) => state.copyWith(
          removed: [
            RemovedDevice(clientId: deviceId('gone'), name: 'Outro', letIn: [deviceId('kitchen')], looked: false),
          ],
        ),
      );
      expect(within(card, 'Outro saiu'), findsOneWidget);
      expect(hasFocus(card), isFalse);
      expect(focus()?.debugLabel, 'the title of the page');
    });
  });

  group('a device whose author was removed', () {
    for (final (by, told, noted) in [
      ('by what this device noted, when the service does not tell', false, 1),
      ('by the service, and nothing stays noted', true, 0),
    ]) {
      testWidgets('says so $by, and one let in directly still says by whom', (tester) async {
        await open(
          tester,
          me: 'note',
          devices: [
            for (final d in devicesOf('twelve'))
              told
                  ? d
                  : Device(
                      clientId: d.clientId,
                      name: d.name,
                      addedAt: d.addedAt,
                      lastSeenAt: d.lastSeenAt,
                      way: d.way,
                      noticed: d.noticed,
                      addedBy: d.addedBy,
                    ),
          ],
        );
        await remove(tester, 'officeCel');
        client.removes(told: told);
        await tester.pump();
        await tester.ensureVisible(says('Manter os 2'));
        await seenLongEnough(tester);
        await press(tester, says('Manter os 2'));
        expect(line('show'), 'Entrou por um aparelho removido, 19 dez');
        expect(line('officeNote'), 'Por Computador do escritório, 12 dez');
        expect(client.state.removed, hasLength(noted));
        await tester.ensureVisible(rowButton('show'));
        await tester.pump();
        await press(tester, rowButton('show'));
        expect(within(row('show'), 'Um aparelho removido'), findsOneWidget);
        await tester.ensureVisible(rowButton('officeNote'));
        await tester.pump();
        await press(tester, rowButton('officeNote'));
        // It did let one in: those that only moved up to its author are not named, there or anywhere.
        expect(within(row('officeNote'), 'Monitor da recepção'), findsOneWidget);
        // In the other order it stands on its own, as with no author, and no line goes to it.
        await tester.ensureVisible(says('Quem deixou entrar').first);
        await tester.pump();
        await press(tester, says('Quem deixou entrar').first);
        expect(tester.widget<DeviceRow>(row('show')).place.drawn, isFalse);
        expect(tester.widget<DeviceRow>(row('monitor')).place.drawn, isTrue);
        expect(line('show'), 'Entrou por um aparelho removido, 19 dez');
      });
    }

    testWidgets('says so on the devices that did not remove it too, at once', (tester) async {
      await open(tester, set: 'twelve', me: 'note');
      expect(line('show'), 'Por Celular do escritório, 19 dez');
      client.leaves(deviceId('officeCel'));
      await tester.pump();
      expect(line('show'), 'Entrou por um aparelho removido, 19 dez');
      expect(card, findsNothing);
      client.leaves(deviceId('officeNote'));
      await tester.pump();
      expect(line('monitor'), 'Entrou por um aparelho removido, 22 dez');
      expect(line('show'), 'Entrou por um aparelho removido, 19 dez');
    });

    testWidgets('is in the card once, whatever the chain', (tester) async {
      await open(tester, set: 'twelve', me: 'office');
      for (final key in ['note', 'pc']) {
        await tester.ensureVisible(rowButton(key));
        await tester.pump();
        await remove(tester, key);
        client.removes();
        await tester.pump();
        await tester.pump();
      }
      expect(within(card, '2 aparelhos saíram'), findsOneWidget);
      expect(within(card, 'Celular'), findsOneWidget);
      await tester.ensureVisible(says(RegExp('^Manter')));
      await seenLongEnough(tester);
      await press(tester, says(RegExp('^Manter')));
      expect(line('cel'), 'Entrou por um aparelho removido, 23 nov');
    });
  });

  group('a press on what the owner did not see there', () {
    Future<void> asked(WidgetTester tester) async {
      await press(tester, rowButton('kitchen'));
      await press(tester, says('Remover'));
      await askedLongEnough(tester);
    }

    testWidgets('does not remove a device by a button that moved there', (tester) async {
      await open(tester);
      await asked(tester);
      // The connection goes, and what the page says of it moves everything down.
      client.goesOffline();
      await tester.pump();
      await tester.pump();
      expect(says('Cancelar'), findsNothing, reason: 'it asks no more');
      expect(find.bySemanticsLabel('Sem a confirmação, nada foi feito.'), findsOneWidget);
      await press(tester, says('Remover'));
      expect(client.state.removals, isEmpty);
      expect(client.commandsOf<RemoveDevice>(), isEmpty);
    });

    testWidgets('does not remove a device that another one took the place of', (tester) async {
      await open(tester);
      await asked(tester);
      final at = tester.getCenter(says('Confirmar: remover'));
      client.leaves(deviceId('note'));
      await tester.pump();
      await tester.tapAt(at);
      await tester.pump();
      await tester.tapAt(at);
      await tester.pump();
      expect(client.commandsOf<RemoveDevice>(), isEmpty);
    });

    testWidgets('does not remove a device that is called something else now, or takes others with it', (tester) async {
      await open(tester);
      await asked(tester);
      client.renames(deviceId('kitchen'), 'Tablet da sala');
      await tester.pump();
      await tester.pump();
      expect(says('Remover'), findsOneWidget);
      expect(end('kitchen'), ['visto ontem']);
      await press(tester, says('Remover'));
      await askedLongEnough(tester);
      client.tells([...client.devices, aDevice('late', name: 'TV', by: 'kitchen')]);
      await tester.pump();
      await tester.pump();
      expect(says('Remover'), findsOneWidget);
      expect(client.commandsOf<RemoveDevice>(), isEmpty);
    });

    testWidgets('does not remove a device by a finger that went down too soon, however late it comes up', (
      tester,
    ) async {
      await open(tester);
      await press(tester, rowButton('kitchen'));
      await press(tester, says('Remover'));
      final finger = await tester.startGesture(tester.getCenter(says('Confirmar: remover')));
      await tester.pump(const Duration(seconds: 1));
      await finger.up();
      await tester.pump();
      expect(client.commandsOf<RemoveDevice>(), isEmpty);
      await askedLongEnough(tester);
      await press(tester, says('Confirmar: remover'));
      expect(client.commandsOf<RemoveDevice>(), hasLength(1));
    });

    testWidgets('shows that a press did nothing, and says why, until one counts', (tester) async {
      await open(tester);
      double faint() => tester
          .widget<Opacity>(find.ancestor(of: says('Confirmar: remover'), matching: find.byType(Opacity)).first)
          .opacity;
      await press(tester, rowButton('kitchen'));
      await press(tester, says('Remover'));
      await press(tester, says('Confirmar: remover'));
      expect(faint(), faintOpacity);
      expect(says('A tela acabou de mudar. Os botões voltam em um segundo.'), findsOneWidget);
      await askedLongEnough(tester);
      expect(faint(), 1);
      await hushed(tester);
    });

    testWidgets('does not remove a device whose question was left for another device', (tester) async {
      await open(tester);
      await asked(tester);
      await press(tester, rowButton('pc'));
      expect(end('kitchen'), ['visto ontem']);
      await press(tester, rowButton('kitchen'));
      await askedLongEnough(tester);
      expect(says('Cancelar'), findsNothing);
      await press(tester, says('Remover'));
      expect(client.commandsOf<RemoveDevice>(), isEmpty);
    });

    testWidgets('does not keep the devices that are left by the second half of a double tap', (tester) async {
      await open(tester, set: 'twelve', me: 'note');
      await remove(tester, 'officeCel');
      client.removes();
      await tester.pump();
      await tester.pump();
      await tester.ensureVisible(says('Manter os 2'));
      await press(tester, says('Manter os 2'));
      expect(card, findsOneWidget);
      await seenLongEnough(tester);
      // One of them leaves by another device: what the button is about is no longer the same.
      client.leaves(deviceId('spare'));
      await tester.pump();
      await tester.ensureVisible(says('Manter'));
      await tester.pump();
      await press(tester, says('Manter'));
      expect(card, findsOneWidget);
      await seenLongEnough(tester);
      await press(tester, says('Manter'));
      expect(card, findsNothing);
      await hushed(tester);
    });

    testWidgets('does not keep nor remove, from the card, one that is called something else now', (tester) async {
      await open(tester, set: 'twelve', me: 'note', size: const Size(390, 1400));
      await remove(tester, 'officeCel');
      client.removes();
      await seenLongEnough(tester);
      client.renames(deviceId('show'), 'Tablet da festa');
      await tester.pump();
      await press(tester, says('Manter os 2'));
      expect(card, findsOneWidget);
      await hushed(tester);
      final button = find.bySemanticsLabel(RegExp('^Remover .*Tablet da festa'));
      await tester.tap(button);
      await askedLongEnough(tester);
      client.renames(deviceId('show'), 'Tablet da feira');
      await tester.pump();
      await tester.pump();
      expect(within(card, 'Confirmar'), findsNothing);
      await tester.tap(find.bySemanticsLabel(RegExp('^Remover .*Tablet da feira')));
      await tester.pump();
      expect(client.commandsOf<RemoveDevice>(), hasLength(1), reason: 'only that of the one that left');
    });

    testWidgets('asks of one device at a time in the card and the list', (tester) async {
      await open(tester, set: 'twelve', me: 'note');
      await remove(tester, 'officeCel');
      client.removes();
      await tester.pump();
      await tester.pump();
      await tester.tap(find.bySemanticsLabel(RegExp('^Remover .*Tablet da mostra')));
      await tester.pump();
      await tester.tap(find.bySemanticsLabel(RegExp('^Remover .*Celular reserva')));
      await tester.pump();
      await tester.pump();
      expect(says('Cancelar'), findsOneWidget);
      expect(find.bySemanticsLabel(RegExp('^Confirmar .*Celular reserva')), findsOneWidget);
    });
  });

  group('the way back', () {
    testWidgets('is Escape, one step at a time: the question, the open device, the page', (tester) async {
      await open(tester);
      await press(tester, rowButton('kitchen'));
      await press(tester, says('Remover'));
      Future<void> escape() async {
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await tester.pump();
      }

      await escape();
      expect(says('Cancelar'), findsNothing);
      expect(find.byType(DeviceFacts), findsOneWidget);
      await escape();
      expect(find.byType(DeviceFacts), findsNothing);
      expect(hasFocus(rowButton('kitchen')), isTrue);
      await escape();
      expect(history.hash, FixedRoute.settings.hash);
    });

    testWidgets("is the device's own back, which leaves the page whatever is open in it", (tester) async {
      await open(tester);
      await press(tester, rowButton('kitchen'));
      await press(tester, says('Remover'));
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(history.hash, FixedRoute.settings.hash);
      expect(client.commandsOf<RemoveDevice>(), isEmpty);
    });

    testWidgets('is still there for the keyboard once the button of a removal is gone', (tester) async {
      await open(tester);
      await press(tester, rowButton('kitchen'));
      final button = find.byType(RemoveButton);
      for (var i = 0; i < 20 && !hasFocus(button); i++) {
        await tester.sendKeyEvent(LogicalKeyboardKey.tab);
        await tester.pump();
      }
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await askedLongEnough(tester);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pump();
      await tester.pump();
      expect(client.commandsOf<RemoveDevice>(), hasLength(1));
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pump();
      expect(tester.widget<DeviceRow>(row('kitchen')).isOpen, isFalse);
      expect(history.hash, FixedRoute.devices.hash);
    });

    testWidgets('is to a page with no device open, the next time', (tester) async {
      await open(tester);
      await press(tester, rowButton('kitchen'));
      await tester.binding.handlePopRoute();
      await arrived(tester);
      expect(find.byType(DevicesScreen), findsNothing);
      RouterScope.of(tester.element(find.byType(SettingsScreen))).go(FixedRoute.devices, beside: false);
      await arrived(tester);
      expect(tester.widget<DeviceRow>(row('kitchen')).isOpen, isFalse);
    });

    testWidgets('is an arrow only where the settings are not beside the page', (tester) async {
      await open(tester);
      expect(find.bySemanticsLabel('Voltar aos ajustes'), findsOneWidget);
      resize(tester, halves);
      await tester.pumpAndSettle();
      expect(find.bySemanticsLabel('Voltar aos ajustes'), findsNothing);
    });
  });

  group('an event rebuilds', () {
    testWidgets('nothing of the page when it shows nothing of it', (tester) async {
      await open(tester, set: 'twelve');
      await press(tester, rowButton('kitchen'));
      Future<List<Element>> ofPage(void Function() event) async {
        final rebuilt = await rebuiltBy(tester, event);
        final elsewhere = outside(rebuilt, find.byType(DevicesScreen)).toSet();
        return [
          for (final each in rebuilt)
            if (!elsewhere.contains(each)) each,
        ];
      }

      expect(await ofPage(() => client.change((state) => state.copyWith(spaceFull: (false,)))), isEmpty);
      expect(await ofPage(() => client.change((state) => hears(state, talkWith('Pipa'), said('chegou')))), isEmpty);
      // The service tells the whole list again at each change of one, in objects of their own.
      expect(await ofPage(() => client.tells([for (final d in client.devices) Device.fromJson(d.toJson())])), isEmpty);
    });

    testWidgets('one row when only that device was seen again', (tester) async {
      await open(tester, set: 'twelve');
      await press(tester, says('Quem deixou entrar'));
      final rebuilt = await rebuiltBy(tester, () => client.seesAgain(deviceId('kitchen')));
      expect(end('kitchen'), ['em uso agora']);
      expect(rebuilt, isNotEmpty);
      expect(outside(rebuilt, row('kitchen')), isEmpty);
    });
  });

  for (final (name, size) in [('phone', phone), ('halves', halves), ('side', side), ('three', three)]) {
    for (final scale in [1.0, 2.0]) {
      testWidgets('nothing is cut at $name with text of ${scale}x: the list, a question and the card', (tester) async {
        await open(tester, set: 'twelve', me: 'note', size: size, textScale: scale);
        await press(tester, says('Quem deixou entrar').first);
        await tester.ensureVisible(rowButton('officeCel'));
        await tester.pump();
        await remove(tester, 'officeCel');
        client.removes();
        await tester.pump();
        await tester.pump();
        expect(tester.takeException(), isNull);
        for (final each in find.byType(Text).evaluate()) {
          final box = each.renderObject! as RenderBox;
          final at = box.localToGlobal(Offset.zero);
          expect(at.dx, greaterThanOrEqualTo(0), reason: '$each');
          expect(at.dx + box.size.width, lessThanOrEqualTo(size.width + 0.5), reason: '$each');
        }
      });
    }
  }
}
