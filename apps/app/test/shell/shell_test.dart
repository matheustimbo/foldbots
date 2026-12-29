import 'package:app/routes/route.dart';
import 'package:app/screens/home/favorites.dart';
import 'package:app/screens/home/home_screen.dart';
import 'package:app/screens/home/search_field.dart';
import 'package:app/screens/home/talk_row.dart';
import 'package:app/screens/panel/panel_screen.dart';
import 'package:app/screens/settings/settings_screen.dart';
import 'package:app/screens/talk/talk_screen.dart';
import 'package:app/shell/empty_side.dart';
import 'package:app/shell/layout.dart';
import 'package:app/shell/menus.dart';
import 'package:app/shell/places.dart';
import 'package:app/ui/carry.dart';
import 'package:app/ui/moved.dart';
import 'package:app/words/native_pt_br.dart';
import 'package:app/words/words.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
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
  Finder inList(String name) => find.descendant(of: find.byType(HomeScreen), matching: find.text(name));
  Future<void> press(WidgetTester tester, String label) async {
    await tester.tap(find.bySemanticsLabel(label));
    await tester.pumpAndSettle();
  }

  group('puts things by the width of the window:', () {
    testWidgets('a phone has the list, from side to side', (tester) async {
      await showApp(tester, client: client());
      expect(at(tester, HomeScreen), Offset.zero & phone);
      expect(find.byType(EmptySide), findsNothing);
    });

    testWidgets('from 600 the list and what it opens are halves', (tester) async {
      await showApp(tester, client: client(), size: halves);
      expect(at(tester, HomeScreen), const Rect.fromLTRB(0, 0, 360, 800));
      expect(at(tester, EmptySide), const Rect.fromLTRB(360, 0, 720, 800));
    });

    testWidgets('from 744 the places are a bar at the side, and no drawer', (tester) async {
      for (final (width, hasBar) in [(743.0, false), (744.0, true), (1300.0, true)]) {
        await showApp(tester, client: client(), size: Size(width, 800));
        expect(find.byType(Places), hasBar ? findsOneWidget : findsNothing, reason: '$width');
        expect(find.byType(PlacesButton), hasBar ? findsNothing : findsOneWidget, reason: '$width');
        await tester.pumpWidget(const SizedBox());
      }
    });

    testWidgets('from 840 the list is a third of the rest, no less than 305 and no more than 390', (tester) async {
      for (final (width, list) in [(840.0, 305.0), (1068.0, 320.0), (1300.0, 390.0)]) {
        await showApp(tester, client: client(), size: Size(width, 800));
        expect(at(tester, HomeScreen).left, Rail.narrow, reason: '$width');
        expect(at(tester, HomeScreen).width, moreOrLessEquals(list), reason: '$width');
        expect(at(tester, EmptySide), Rect.fromLTRB(Rail.narrow + list, 0, width, 800), reason: '$width');
        await tester.pumpWidget(const SizedBox());
      }
    });

    testWidgets('from 1200 a third column stands beside an open conversation, and only then', (tester) async {
      await showApp(tester, client: client(), size: three);
      expect(find.byType(PanelScreen), findsNothing);
      await tester.tap(inList('Pipa'));
      await tester.pumpAndSettle();
      expect(at(tester, PanelScreen), const Rect.fromLTRB(1000, 0, 1300, 900));
      expect(at(tester, TalkScreen), const Rect.fromLTRB(458, 0, 1000, 900));
    });

    testWidgets('the buttons and the search float over the list, near the thumb and the top', (tester) async {
      await showApp(tester, client: client(), size: const Size(402, 874));
      final places = tester.getRect(find.byType(PlacesButton));
      expect(places, const Rect.fromLTWH(14, 12, 44, 44));
      expect(tester.getRect(find.byType(PlusButton)), const Rect.fromLTWH(344, 12, 44, 44));
      expect(tester.getRect(find.byType(SearchField)), const Rect.fromLTRB(66, 815, 389, 861));
      expect(tester.getRect(find.byType(ActionsButton)).left, 13);
      expect(tester.getTopLeft(find.byType(CustomScrollView)).dy, 0, reason: 'the list goes under them');
      expect(tester.getRect(find.byType(TalkRow).first).width, 372);
    });
  });

  testWidgets('a window that grows keeps the page that was open', (tester) async {
    await showApp(tester, client: client(), at: const TalkRoute(ChannelId('talk-Pipa')).hash);
    final page = tester.element(find.byType(TalkScreen));
    expect(find.byType(HomeScreen), findsNothing, reason: 'the page hides the list');
    for (final size in [halves, side, three, phone]) {
      resize(tester, size);
      await tester.pumpAndSettle();
      expect(tester.element(find.byType(TalkScreen)), same(page), reason: '$size');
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
    await tester.tap(inList('Pipa'));
    await tester.pumpAndSettle();
    await tester.tap(inList('Coral'));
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

  group('the bar of the places', () {
    testWidgets('opens to show the names, beside the rest and not over it, and the device keeps that', (tester) async {
      final device = TestDevice();
      await showApp(tester, client: client(), size: three, device: device);
      final (list, side) = (at(tester, HomeScreen), at(tester, EmptySide));
      expect(find.text(t.places.tasks), findsNothing);
      await press(tester, nativeWords.placeNames);
      expect(find.text(t.places.tasks), findsOneWidget);
      expect(at(tester, HomeScreen).left, Rail.wide);
      expect(at(tester, EmptySide), Rect.fromLTRB(at(tester, HomeScreen).right, 0, side.right, side.bottom));
      await tester.pumpWidget(const SizedBox());
      await showApp(tester, client: client(), size: three, device: device);
      expect(at(tester, HomeScreen).left, Rail.wide);
      await press(tester, nativeWords.placeNames);
      expect(at(tester, HomeScreen), list);
      expect(tester.takeException(), isNull);
    });

    testWidgets('leads to the settings and back, and stays', (tester) async {
      await showApp(tester, client: client(), size: side);
      await press(tester, t.places.settings);
      expect(find.byType(SettingsScreen), findsOneWidget);
      expect(find.byType(Places), findsOneWidget);
      await press(tester, t.places.bots);
      expect(find.byType(HomeScreen), findsOneWidget);
      expect(tester.router.value, FixedRoute.home);
    });

    testWidgets('names the icon that is under the pointer', (tester) async {
      await showApp(tester, client: client(), size: side);
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: Offset.zero);
      await mouse.moveTo(tester.getCenter(find.bySemanticsLabel(t.places.settings)));
      await tester.pumpAndSettle();
      expect(tester.getRect(find.text(t.places.settings)).left, greaterThan(Rail.narrow - 10));
      await mouse.moveTo(const Offset(700, 700));
      await tester.pumpAndSettle();
      expect(find.text(t.places.settings), findsNothing);
      await mouse.removePointer();
    });

    testWidgets('has room for its names at 200% text', (tester) async {
      await showApp(tester, client: client(), size: three, textScale: 2);
      await press(tester, nativeWords.placeNames);
      expect(tester.takeException(), isNull);
      expect(tester.renderObject<RenderParagraph>(find.text(t.places.library)).didExceedMaxLines, isFalse);
    });
  });

  testWidgets('with nobody waiting, the side has bots to talk to, and says nothing of the keyboard', (tester) async {
    await showApp(tester, client: client(), size: three);
    final side = find.byType(EmptySide);
    Finder there(String text) => find.descendant(of: side, matching: find.text(text));
    expect(there(t.home.noneWaiting), findsOneWidget);
    for (final name in ['Bento', 'Pipa', 'Coral']) {
      expect(there(name), findsOneWidget);
    }
    await tester.tap(there('Pipa'));
    await tester.pumpAndSettle();
    expect(tester.router.value, const TalkRoute(ChannelId('talk-Pipa')));
  });

  group('the places', () {
    Future<void> open(WidgetTester tester) => press(tester, t.places.label);

    testWidgets('lead to the settings, which take the place of the list and give it back as it was', (tester) async {
      await showApp(tester, client: client());
      final list = tester.element(find.byType(HomeScreen));
      await open(tester);
      await press(tester, t.places.settings);
      expect(find.byType(Places), findsNothing);
      expect(find.byType(SettingsScreen), findsOneWidget);
      expect(find.text('Pipa').hitTestable(), findsNothing);
      await press(tester, t.conversation.back);
      expect(find.byType(SettingsScreen), findsNothing);
      expect(tester.element(find.byType(HomeScreen)), same(list));
    });

    testWidgets('open in a drawer of most of a phone, which Escape and the back of the device close', (tester) async {
      await showApp(tester, client: client());
      await open(tester);
      expect(tester.getSize(find.byType(Places)).width, moreOrLessEquals(390 * 0.83));
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(find.byType(Places), findsNothing);
      expect(FocusManager.instance.primaryFocus?.debugLabel, 'the places');
      await open(tester);
      expect(await tester.binding.handlePopRoute(), isTrue);
      await tester.pumpAndSettle();
      expect(find.byType(Places), findsNothing);
      await open(tester);
      await press(tester, t.places.bots);
      expect((find.byType(Places).evaluate().length, tester.router.value), (0, FixedRoute.home));
    });

    testWidgets('say what does not exist yet', (tester) async {
      await showApp(tester, client: client());
      await open(tester);
      await press(tester, t.places.library);
      expect(find.text(t.places.notYet(t.places.library)), findsOneWidget);
      await tester.pump(const Duration(seconds: 6));
      expect(find.text(t.places.notYet(t.places.library)), findsNothing);
    });

    testWidgets('say how many bots need the owner', (tester) async {
      final it = client();
      await showApp(tester, client: it);
      await open(tester);
      it.change((state) => doing(state, 'Pipa', BotActivityKnown.error));
      await tester.pumpAndSettle();
      expect(find.bySemanticsLabel('Bots, ${t.places.waiting(1)}'), findsOneWidget);
    });

    testWidgets('have the bots that the owner pinned, which lead to their conversations', (tester) async {
      await showApp(tester, client: client());
      await open(tester);
      expect(find.text(t.places.favorites), findsNothing);
      await tester.pumpWidget(const SizedBox());
      await showApp(tester, client: FakeClient(space([bot('Bento'), bot('Pipa', job: 'Site', pinned: true)])));
      await open(tester);
      expect(find.text(t.places.favorites), findsOneWidget);
      await tester.tap(find.descendant(of: find.byType(Places), matching: find.bySemanticsLabel('Site, Pipa')));
      await tester.pumpAndSettle();
      expect(tester.router.value, TalkRoute(talkWith('Pipa')));
      expect(find.byType(Places), findsNothing);
    });

    testWidgets('have room for the largest text, on the smallest phone', (tester) async {
      await showApp(
        tester,
        client: FakeClient(space([bot('Pipa', job: 'Site', pinned: true)])),
        size: const Size(320, 568),
        textScale: 2,
      );
      await open(tester);
      expect(tester.takeException(), isNull);
    });
  });

  group('a page that turns', () {
    Future<void> after(WidgetTester tester, int ms) async {
      for (var i = 0; i < ms; i += 16) {
        await tester.pump(const Duration(milliseconds: 16));
      }
    }

    final carry = find.byType(CarryLayer);
    bool carries(WidgetTester tester) => tester.state<CarryLayerState>(carry).carries;

    testWidgets('opens out of its row, and the way back leaves only the list', (tester) async {
      await showApp(tester, client: client(), moves: true);
      await tester.tap(find.descendant(of: find.byType(TalkRow), matching: find.text('Pipa')));
      await tester.pump();
      await after(tester, 100);
      expect(find.byType(HomeScreen), findsOneWidget, reason: 'the list is seen around it');
      expect(carries(tester), isTrue);
      await after(tester, 500);
      expect(find.byType(HomeScreen), findsNothing);
      expect((carries(tester), at(tester, TalkScreen)), (false, Offset.zero & phone));
      await tester.binding.handlePopRoute();
      await tester.pump();
      await after(tester, 100);
      expect(find.byType(TalkScreen), findsOneWidget, reason: 'on its way out');
      expect(find.text('Coral').hitTestable(), findsOneWidget, reason: 'the list takes a press already');
      await after(tester, 500);
      expect(find.byType(TalkScreen), findsNothing);
      expect(carries(tester), isFalse);
    });

    testWidgets('leaves nothing behind when another press comes before it is there', (tester) async {
      await showApp(tester, client: client(), moves: true);
      for (final wait in [0, 60, 200]) {
        await tester.tap(find.descendant(of: find.byType(TalkRow), matching: find.text('Pipa')));
        await tester.pump();
        await after(tester, wait);
        await tester.binding.handlePopRoute();
        await tester.pump();
        await after(tester, wait);
      }
      await tester.tap(find.descendant(of: find.byType(TalkRow), matching: find.text('Coral')));
      await tester.pump();
      await after(tester, 700);
      expect((find.byType(TalkScreen).evaluate().length, carries(tester)), (1, false));
      expect(find.byType(HomeScreen), findsNothing);
      expect(tester.router.value, const TalkRoute(ChannelId('talk-Coral')));
      expect(tester.takeException(), isNull);
    });

    testWidgets('is there at once when the window changes, or the owner asks for less motion', (tester) async {
      await showApp(tester, client: client(), moves: true);
      await tester.tap(find.descendant(of: find.byType(TalkRow), matching: find.text('Pipa')));
      await tester.pump();
      await after(tester, 60);
      resize(tester, side);
      await tester.pump();
      expect(at(tester, TalkScreen), const Rect.fromLTRB(320, 0, 1000, 800));
      expect(carries(tester), isFalse);
      resize(tester, phone);
      await tester.pump();
      await tester.binding.handlePopRoute();
      await tester.pump();
      await after(tester, 60);
      tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(reduceMotion: true);
      await tester.pump();
      await tester.pump();
      expect(find.byType(TalkScreen), findsNothing);
      expect((carries(tester), at(tester, HomeScreen)), (false, Offset.zero & phone));
    });

    testWidgets('does not leave rows veiled after opening by row or favorite when widened or channel goes', (
      tester,
    ) async {
      void expectNoRowVeil() {
        for (final element in find.byType(TalkRow).evaluate()) {
          final moved = find.descendant(of: find.byWidget(element.widget), matching: find.byType(Moved)).first;
          expect(moved, isNot(paints..rect()));
        }
      }

      // Open by row, wait for completion, then widen window.
      await showApp(tester, client: client(), moves: true);
      await tester.tap(find.descendant(of: find.byType(TalkRow), matching: find.text('Pipa')));
      await tester.pump();
      await after(tester, 500);
      resize(tester, side);
      await tester.pump();
      expectNoRowVeil();

      // Open by favorite, wait for completion, then widen window.
      await tester.pumpWidget(const SizedBox());
      final pinned = FakeClient(space([bot('Bento'), bot('Pipa', job: 'Site', pinned: true), bot('Coral')]));
      await showApp(tester, client: pinned, moves: true);
      await tester.tap(find.descendant(of: find.byType(Favorites), matching: find.bySemanticsLabel('Site, Pipa')));
      await tester.pump();
      await after(tester, 500);
      resize(tester, side);
      await tester.pump();
      expectNoRowVeil();

      // Open by row, wait for completion, then the open channel ceases to exist.
      await tester.pumpWidget(const SizedBox());
      final shrinking = client();
      await showApp(tester, client: shrinking, moves: true);
      await tester.tap(find.descendant(of: find.byType(TalkRow), matching: find.text('Pipa')));
      await tester.pump();
      await after(tester, 500);
      shrinking.change((state) => state.copyWith(channels: [talk('Bento'), talk('Coral')]));
      await tester.pump();
      await tester.pump();
      expectNoRowVeil();
    });

    testWidgets('a double tap does not act on a page that is still coming in', (tester) async {
      final device = TestDevice();
      await showApp(tester, client: client(), at: FixedRoute.settings.hash, device: device, moves: true);
      await tester.pumpAndSettle();
      final row = find.bySemanticsLabel(RegExp('^Aparência\n'));
      final spot = tester.getCenter(row);
      await tester.tapAt(spot);
      await tester.pump();
      await after(tester, 80);
      // Second quick tap at the same spot while LookScreen is still sliding in.
      await tester.tapAt(spot);
      await tester.pump();
      await after(tester, 500);
      expect(tester.router.value, FixedRoute.look);
      expect(device.kept['foldbots.theme'], isNull);
    });

    testWidgets('closing a drawer while it opens does not jump to fully open first', (tester) async {
      await showApp(tester, client: client(), moves: true);
      await tester.tap(find.bySemanticsLabel(t.places.label));
      await tester.pump();
      await after(tester, 64);
      final openingRight = tester.getTopRight(find.byType(Places)).dx;
      expect(openingRight, inExclusiveRange(10.0, 390 * 0.83 - 10));
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 16));
      final closingRight = tester.getTopRight(find.byType(Places)).dx;
      expect(closingRight, lessThanOrEqualTo(openingRight + 1));
      await after(tester, 400);
      expect(find.byType(Places), findsNothing);
    });
  });

  testWidgets('opening appearance from the actions menu goes back to the list, not settings', (tester) async {
    await showApp(tester, client: client());
    await tester.tap(find.byType(ActionsButton));
    await tester.pumpAndSettle();
    await tester.tap(find.text(t.settings.look));
    await tester.pumpAndSettle();
    expect(tester.router.value, FixedRoute.look);
    await tester.tap(find.bySemanticsLabel(t.conversation.back));
    await tester.pumpAndSettle();
    expect(tester.router.value, FixedRoute.home);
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
