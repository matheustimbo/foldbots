import 'package:app/routes/route.dart';
import 'package:app/shell/places.dart';
import 'package:app/ui/menu_row.dart';
import 'package:app/words/words.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart';

/// The plus button, and the menu of what it makes.
void main() {
  setUpAll(loadFonts);
  const both = {AbilityKnown.makeBots, AbilityKnown.channels};
  FakeClient client([Set<AbilityKnown> abilities = both]) =>
      FakeClient(space([bot('Bento'), bot('Pipa')]).copyWith(abilities: abilities));
  final plus = find.byType(PlusButton);
  final rows = find.byType(MenuRow);
  String? focused() => FocusManager.instance.primaryFocus?.debugLabel;
  Future<void> open(WidgetTester tester) async {
    await tester.tap(plus);
    await tester.pumpAndSettle();
  }

  for (final (where, size) in [('on a phone', phone), ('in halves', halves), ('beside the list', side)]) {
    testWidgets('leads to the page of a new channel and to that of a new bot, $where', (tester) async {
      final history = await showApp(tester, client: client(), size: size);
      for (final (name, to) in [
        (t.create.channel.name, FixedRoute.newChannel),
        (t.create.bot.name, FixedRoute.newBot),
      ]) {
        await open(tester);
        expect(rows, findsNWidgets(3));
        await tester.tap(find.text(name));
        await tester.pumpAndSettle();
        expect(history.hash, to.hash);
        expect(rows, findsNothing);
        tester.router.go(FixedRoute.home, beside: true);
        await tester.pumpAndSettle();
      }
    });
  }

  testWidgets('stands under its button at the top, and over the one at the foot', (tester) async {
    Rect menu() => tester.getRect(
      find
          .ancestor(of: rows.first, matching: find.byWidgetPredicate((widget) => widget is SingleChildScrollView))
          .first,
    );
    for (final size in [phone, halves, side]) {
      await showApp(tester, client: client(), size: size);
      await open(tester);
      expect((menu().width, menu().top), (300, tester.getRect(plus).bottom + 8), reason: '$size');
      expect(menu().right, lessThanOrEqualTo(size.width - 12));
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      await tester.tap(find.byType(ActionsButton));
      await tester.pumpAndSettle();
      expect(menu().bottom, tester.getRect(find.byType(ActionsButton)).top - 8, reason: '$size');
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets('of the actions has what the service makes, and the look of the app', (tester) async {
    final history = await showApp(tester, client: client());
    List<String> names() => [
      for (final row in tester.widgetList<MenuRow>(rows))
        if (!row.off) row.name,
    ];
    await tester.tap(find.byType(ActionsButton));
    await tester.pumpAndSettle();
    expect(names(), [t.create.bot.name, t.create.channel.name, t.settings.look]);
    await tester.tap(find.text(t.settings.look));
    await tester.pumpAndSettle();
    expect(history.hash, FixedRoute.look.hash);
    await tester.pumpWidget(const SizedBox());
    await showApp(tester, client: client(const {}));
    await tester.tap(find.byType(ActionsButton));
    await tester.pumpAndSettle();
    expect(names(), [t.settings.look]);
  });

  testWidgets('comes and goes with its motion, and takes no press on its way out', (tester) async {
    await showApp(tester, client: client(), moves: true);
    await tester.tap(plus);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(rows, findsNWidgets(3));
    // Closed before it was all there.
    await tester.tapAt(const Offset(200, 700));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 60));
    expect(rows, findsNWidgets(3), reason: 'a picture of it goes');
    expect(rows.hitTestable(), findsNothing);
    await tester.pump(const Duration(milliseconds: 200));
    await tester.pump();
    expect(rows, findsNothing);
    expect(focused(), 'the plus button');
  });

  testWidgets('says what this service does not make, and closes', (tester) async {
    final history = await showApp(tester, client: client({AbilityKnown.channels}));
    for (final name in [t.create.request.name, t.create.bot.name]) {
      await open(tester);
      await tester.tap(find.text(name));
      await tester.pump();
      await tester.pump();
      expect(find.text(t.places.notYet(name)), findsOneWidget);
      expect((rows.evaluate().length, history.hash), (0, '#/'));
      await tester.pump(const Duration(seconds: 6));
    }
  });

  testWidgets('with an older service there is no menu, and with no bot yet it makes the first', (tester) async {
    final older = client(const {});
    final history = await showApp(tester, client: older);
    await tester.tap(find.bySemanticsLabel(t.places.newRequest));
    await tester.pump();
    expect((rows.evaluate().length, find.text(t.places.notYet(t.places.newRequest)).evaluate().length), (0, 1));
    await tester.pump(const Duration(seconds: 6));
    older.put(space(const []).copyWith(abilities: both));
    await tester.pumpAndSettle();
    await tester.tap(plus);
    await tester.pumpAndSettle();
    expect(history.hash, FixedRoute.newBot.hash);
  });

  testWidgets('is walked with the keyboard, and gives the focus back', (tester) async {
    final history = await showApp(tester, client: client(), size: side);
    String? name() => FocusManager.instance.primaryFocus?.context?.findAncestorWidgetOfExactType<MenuRow>()?.name;
    focusIn(tester, plus);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(focused(), 'the menu');
    final walked = <String?>[];
    for (final key in [
      LogicalKeyboardKey.arrowUp,
      LogicalKeyboardKey.tab,
      LogicalKeyboardKey.arrowDown,
      LogicalKeyboardKey.arrowUp,
    ]) {
      await tester.sendKeyEvent(key);
      await tester.pump();
      walked.add(name());
    }
    final (request, bot, channel) = (t.create.request.name, t.create.bot.name, t.create.channel.name);
    expect(walked, [channel, request, bot, request]);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect((rows.evaluate().length, focused(), history.hash), (0, 'the plus button', '#/'));
  });

  testWidgets('goes with a tap beside it or the back of the device, and hides the page from a screen reader', (
    tester,
  ) async {
    await showApp(tester, client: client());
    await open(tester);
    expect(find.semantics.byLabel(RegExp('Bento')), findsNothing);
    expect(find.semantics.byLabel(t.create.label), findsOne);
    await tester.tapAt(const Offset(200, 700));
    await tester.pumpAndSettle();
    expect((rows.evaluate().length, focused()), (0, 'the plus button'));
    expect(find.semantics.byLabel(RegExp('Bento')), findsAtLeast(1));
    await open(tester);
    expect(await tester.binding.handlePopRoute(), isTrue);
    await tester.pumpAndSettle();
    expect(rows, findsNothing);
  });

  // Android takes the app away without asking when the app has nothing to go back to.
  testWidgets('has the system ask the app for its back while the menu is open over the list', (tester) async {
    final told = <Object?>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'SystemNavigator.setFrameworkHandlesBack') told.add(call.arguments);
      return null;
    });
    addTearDown(() => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, null));
    await showApp(tester, client: client());
    expect(told.last, isFalse);
    await open(tester);
    expect(told.last, isTrue);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(rows, findsNothing);
    expect(told.last, isFalse);
  });
}
