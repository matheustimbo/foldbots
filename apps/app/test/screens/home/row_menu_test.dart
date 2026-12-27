import 'package:app/routes/route.dart';
import 'package:app/screens/home/talk_row.dart';
import 'package:app/ui/menu_row.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../app_kit.dart' hide AppOf;
import '../bots_kit.dart';

/// The menu of a bot's row, as `edit-bot.test.tsx` and `edit-bot-rules.test.tsx` hold it for the React app.
void main() {
  setUpAll(loadFonts);
  final iris = botNamed('Íris');
  final talk = talkWith('Íris');
  const all = ['Abrir a conversa', 'Editar', 'Pausar'];

  Finder row(ChannelId id) => find.byWidgetPredicate((widget) => widget is TalkRow && widget.id.channelId == id);
  List<String> menu(WidgetTester tester) => [
    for (final row in tester.widgetList<MenuRow>(find.byType(MenuRow))) row.name,
  ];
  Rect menuBox(WidgetTester tester) =>
      tester.getRect(find.ancestor(of: find.byType(MenuRow), matching: find.byType(SingleChildScrollView)).first);

  Future<Served> open(
    WidgetTester tester, {
    ClientState? state,
    Size size = side,
    AppRoute at = FixedRoute.home,
  }) async {
    final served = Served(state ?? oficina());
    await showApp(tester, client: served.client, size: size, at: at.hash);
    return served;
  }

  Future<void> rightClick(WidgetTester tester, [ChannelId? id]) async {
    await tester.tap(row(id ?? talk), buttons: kSecondaryMouseButton, kind: PointerDeviceKind.mouse);
    await tester.pumpAndSettle();
  }

  Future<void> focusRow(WidgetTester tester) async {
    Focus.of(tester.element(find.descendant(of: row(talk), matching: find.byType(MouseRegion)).first)).requestFocus();
    await tester.pump();
  }

  for (final (how, opens) in <(String, Future<void> Function(WidgetTester))>[
    ('the right button', rightClick),
    (
      'the menu key',
      (tester) async {
        await focusRow(tester);
        await tester.sendKeyEvent(LogicalKeyboardKey.contextMenu);
        await tester.pumpAndSettle();
      },
    ),
    (
      'Shift+F10',
      (tester) async {
        await focusRow(tester);
        await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
        await tester.sendKeyEvent(LogicalKeyboardKey.f10);
        await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
        await tester.pumpAndSettle();
      },
    ),
  ]) {
    testWidgets('opens by $how, says whose it is, and gives the focus back to the row', (tester) async {
      await open(tester);
      await opens(tester);
      expect(menu(tester), all);
      expect(find.semantics.byLabel(RegExp('Alertas, Íris')), findsAtLeast(1));
      expect(tester.router.value, FixedRoute.home);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(menu(tester), isEmpty);
      expect(isFocused(tester, row(talk)), isTrue);
    });
  }

  testWidgets('opens when a finger holds the row, which is then no press, and not when the list scrolls or it leaves', (
    tester,
  ) async {
    await open(tester, size: phone);
    final leaves = await tester.startGesture(tester.getCenter(row(talk)));
    await tester.pump(kLongPressTimeout ~/ 3);
    await leaves.cancel();
    await tester.pump(kLongPressTimeout);
    final scrolls = await tester.startGesture(tester.getCenter(row(talk)));
    await scrolls.moveBy(const Offset(0, -60));
    await tester.pump(kLongPressTimeout * 2);
    await scrolls.up();
    await tester.pumpAndSettle();
    expect(menu(tester), isEmpty);
    final holds = await tester.startGesture(tester.getCenter(row(talk)));
    await tester.pump(kLongPressTimeout * 1.1);
    expect(menu(tester), all);
    await holds.up();
    await tester.pumpAndSettle();
    expect(menu(tester), all);
    expect(tester.router.value, FixedRoute.home);
    final from = tester.getRect(row(talk));
    expect((menuBox(tester).right, menuBox(tester).top), (phone.width - 12, from.bottom - 8));
  });

  testWidgets('held by the mouse opens nothing, and is a press when it is let go', (tester) async {
    await open(tester);
    final mouse = await tester.startGesture(tester.getCenter(row(talk)), kind: PointerDeviceKind.mouse);
    await tester.pump(kLongPressTimeout * 2);
    expect(menu(tester), isEmpty);
    await mouse.up();
    await tester.pumpAndSettle();
    expect(tester.router.value, TalkRoute(talk));
  });

  testWidgets('stands under the name of the row, beside the list', (tester) async {
    await open(tester);
    await rightClick(tester);
    final from = tester.getRect(row(talk));
    expect((menuBox(tester).left, menuBox(tester).top), (from.left + 70, from.bottom - 8));
  });

  testWidgets('leads to the conversation, which may be the one that is open', (tester) async {
    await open(tester);
    for (var i = 0; i < 2; i++) {
      await rightClick(tester);
      await tester.does(button('Abrir a conversa'));
      expect(tester.router.value, TalkRoute(talk));
      expect(menu(tester), isEmpty);
    }
  });

  testWidgets('leads to the page that edits the bot, which goes back to what was open beside the list', (tester) async {
    final vega = talkWith('Vega');
    await open(tester, at: TalkRoute(vega));
    await rightClick(tester);
    await tester.does(button('Editar'));
    expect(tester.router.value.hash, EditBotRoute(EditPart.all, iris, back: vega).hash);
    await rightClick(tester, vega);
    await tester.does(button('Editar'));
    expect(tester.router.value.hash, EditBotRoute(EditPart.all, botNamed('Vega'), back: vega).hash);
  });

  testWidgets('goes back to the list on a phone', (tester) async {
    await open(tester, size: phone);
    await rightClick(tester);
    await tester.does(button('Editar'));
    expect(tester.router.value.hash, EditBotRoute(EditPart.all, iris).hash);
  });

  testWidgets('pauses with one press and stays in the list, and then resumes', (tester) async {
    final served = await open(tester);
    await rightClick(tester);
    await tester.does(button('Pausar'));
    expect(served.client.commandsOf<PauseBot>().single.botId, iris);
    expect(menu(tester), isEmpty);
    expect((tester.router.value, isFocused(tester, row(talk))), (FixedRoute.home, true));
    served.client.put(oficina(paused: true));
    await tester.pumpAndSettle();
    await rightClick(tester);
    await tester.does(button('Retomar'));
    expect(served.client.commandsOf<ResumeBot>().single.botId, iris);
  });

  testWidgets('says that a bot at work stops now', (tester) async {
    await open(
      tester,
      state: oficina(activity: BotActivityKnown.working),
      at: TalkRoute(talk),
    );
    await rightClick(tester);
    expect(tester.widget<MenuRow>(find.byType(MenuRow).last).says, 'Para agora. O que já foi feito fica na pasta.');
  });

  for (final (abilities, has) in <(Set<AbilityKnown>, List<String>)>[
    ({AbilityKnown.pauseBots}, ['Abrir a conversa', 'Pausar']),
    ({AbilityKnown.makeBots, AbilityKnown.editBots}, ['Abrir a conversa', 'Editar']),
    ({AbilityKnown.removeBots}, ['Abrir a conversa', 'Editar']),
    ({}, []),
    ({AbilityKnown.makeBots}, []),
  ]) {
    testWidgets('has only what the service does: $abilities', (tester) async {
      await open(tester, state: oficina(abilities: abilities));
      await rightClick(tester);
      expect(menu(tester), has);
    });
  }

  testWidgets('is not there on the row of a channel, and goes when the owner goes elsewhere', (tester) async {
    await open(tester);
    await rightClick(tester, const ChannelId('suporte'));
    expect(menu(tester), isEmpty);
    await rightClick(tester);
    expect(menu(tester), all);
    await tester.go(TalkRoute(talk));
    await tester.go(FixedRoute.home);
    expect(menu(tester), isEmpty);
  });
}
