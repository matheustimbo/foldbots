import 'package:app/routes/route.dart';
import 'package:app/screens/home/home_screen.dart';
import 'package:app/screens/panel/panel_screen.dart';
import 'package:app/screens/settings/settings_screen.dart';
import 'package:app/screens/talk/talk_screen.dart';
import 'package:app/shell/empty_side.dart';
import 'package:app/shell/places.dart';
import 'package:app/ui/page_frame.dart';
import 'package:app/words/words.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart';

void main() {
  setUpAll(loadFonts);

  FakeClient client() => FakeClient(space([bot('Bento'), bot('Pipa'), bot('Coral')]));
  Rect at(WidgetTester tester, Type type) => tester.getRect(find.byType(type));
  Future<void> press(WidgetTester tester, String label) async {
    await tester.tap(find.bySemanticsLabel(label));
    await tester.pumpAndSettle();
  }

  group('puts things by the width of the window:', () {
    testWidgets('a phone has the list, and the places at its foot', (tester) async {
      await showApp(tester, client: client());
      expect(at(tester, HomeScreen), Offset.zero & phone);
      expect(at(tester, Places), const Rect.fromLTRB(0, 844 - 64, 390, 844));
      expect(find.byType(EmptySide), findsNothing);
    });

    testWidgets('from 600 the list and what it opens are halves', (tester) async {
      await showApp(tester, client: client(), size: halves);
      expect(at(tester, HomeScreen), const Rect.fromLTRB(0, 0, 360, 800));
      expect(at(tester, EmptySide), const Rect.fromLTRB(360, 0, 720, 800));
      expect(at(tester, Places), const Rect.fromLTRB(0, 800 - 64, 360, 800));
    });

    testWidgets('from 840 the places go to the side, under the bar', (tester) async {
      await showApp(tester, client: client(), size: side);
      expect(at(tester, HomeScreen), const Rect.fromLTRB(0, 0, 460, 800));
      expect(at(tester, Places), const Rect.fromLTRB(0, 64, 92, 800));
      expect(at(tester, EmptySide), const Rect.fromLTRB(460, 0, 1000, 800));
    });

    testWidgets('from 1200 a third column stands beside an open conversation, and only then', (tester) async {
      await showApp(tester, client: client(), size: three);
      expect(find.byType(PanelScreen), findsNothing);
      await tester.tap(find.text('Pipa'));
      await tester.pumpAndSettle();
      expect(at(tester, PanelScreen), const Rect.fromLTRB(1000, 0, 1300, 900));
      expect(at(tester, TalkScreen), const Rect.fromLTRB(460, 0, 1000, 900));
    });
  });

  testWidgets('a window that grows keeps the page that was open', (tester) async {
    await showApp(tester, client: client(), at: const TalkRoute(ChannelId('talk-Pipa')).hash);
    final page = tester.state(find.byType(PageFrame));
    expect(find.byType(HomeScreen), findsNothing, reason: 'the page hides the list');
    for (final size in [halves, side, three, phone]) {
      resize(tester, size);
      await tester.pumpAndSettle();
      expect(tester.state(find.byType(PageFrame)), same(page), reason: '$size');
    }
  });

  testWidgets('on a phone a page is a step that the device takes back', (tester) async {
    final history = await showApp(tester, client: client());
    await tester.tap(find.text('Pipa'));
    await tester.pumpAndSettle();
    expect(at(tester, TalkScreen), Offset.zero & phone);
    expect(history.length, 2);
    expect(await tester.binding.handlePopRoute(), isTrue);
    await tester.pumpAndSettle();
    expect((find.byType(TalkScreen).evaluate().length, history.length), (0, 1));
    expect(find.text('Pipa').hitTestable(), findsOneWidget);
  });

  testWidgets('from the list, the back of the device leaves the app', (tester) async {
    final left = <String>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'SystemNavigator.pop') left.add(call.method);
      return null;
    });
    await showApp(tester, client: client());
    await tester.binding.handlePopRoute();
    expect(left, hasLength(1));
  });

  testWidgets('beside the list, a conversation takes the place of the one before', (tester) async {
    final history = await showApp(tester, client: client(), size: side);
    await tester.tap(find.text('Pipa'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Coral'));
    await tester.pumpAndSettle();
    expect(history.length, 1);
    // From the conversation, Escape goes to its row first.
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byType(EmptySide), findsNothing);
    expect(FocusManager.instance.primaryFocus?.debugLabel, 'a row of the list');
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byType(EmptySide), findsOneWidget);
  });

  testWidgets('the settings take the place of the list, and give it back as it was', (tester) async {
    await showApp(tester, client: client());
    final list = tester.element(find.byType(HomeScreen));
    await press(tester, t.places.settings);
    expect(find.byType(SettingsScreen), findsOneWidget);
    expect(find.text('Pipa').hitTestable(), findsNothing);
    await press(tester, t.places.bots);
    expect(find.byType(SettingsScreen), findsNothing);
    expect(tester.element(find.byType(HomeScreen)), same(list));
  });

  testWidgets('a place that does not exist yet says so', (tester) async {
    await showApp(tester, client: client());
    await press(tester, t.places.tasks);
    expect(find.text(t.places.notYet(t.places.tasks)), findsOneWidget);
    await tester.pump(const Duration(seconds: 6));
    expect(find.text(t.places.notYet(t.places.tasks)), findsNothing);
  });

  testWidgets('the place of the bots says how many need the owner', (tester) async {
    final it = client();
    await showApp(tester, client: it);
    it.change((state) => doing(state, 'Pipa', BotActivityKnown.error));
    await tester.pumpAndSettle();
    expect(find.bySemanticsLabel('Bots, ${t.places.waiting(1)}'), findsOneWidget);
  });

  testWidgets('every route opens, at every width and with the largest text, with nothing cut', (tester) async {
    const routes = [
      ...FixedRoute.values,
      TalkRoute(ChannelId('talk-Pipa')),
      EditChannelRoute(ChannelId('talk-Pipa')),
      EditBotRoute(EditPart.all, BotId('bot-Pipa')),
      EditBotRoute(EditPart.face, BotId('bot-Pipa')),
      EditBotRoute(EditPart.folder, BotId('bot-Pipa')),
    ];
    for (final size in [const Size(320, 568), phone, halves, side, three]) {
      for (final route in routes) {
        for (final scale in [1.0, 2.0]) {
          await tester.pumpWidget(const SizedBox());
          await showApp(tester, client: client(), size: size, at: route.hash, textScale: scale);
          expect(tester.takeException(), isNull, reason: '${route.hash} at $size, text x$scale');
        }
      }
    }
  });

  testWidgets('an address that names a conversation that is not there is not a crash', (tester) async {
    await showApp(tester, client: client(), at: '#/c/nenhuma', size: three);
    expect(find.byType(PanelScreen), findsNothing);
    expect(tester.takeException(), isNull);
  });
}
