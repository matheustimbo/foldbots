import 'package:app/routes/history_memory.dart';
import 'package:app/routes/route.dart';
import 'package:app/screens/bot_face/bot_face_screen.dart';
import 'package:app/screens/edit_bot/edit_bot_screen.dart';
import 'package:app/screens/home/home_screen.dart';
import 'package:app/screens/look/look_screen.dart';
import 'package:app/screens/settings/settings_screen.dart';
import 'package:app/screens/talk/talk_screen.dart';
import 'package:app/shell/swipe_back.dart';
import 'package:app/ui/page_frame.dart';
import 'package:app/ui/scroll_box.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../screens/bots_kit.dart' show oficina;
import '../screens/talk/talk_kit.dart';

/// On iOS a page goes back under the finger.
void main() {
  setUpAll(loadFonts);
  const iOS = TargetPlatformVariant({TargetPlatform.iOS});
  const others = TargetPlatformVariant({TargetPlatform.android, TargetPlatform.macOS, TargetPlatform.linux});
  const edge = Offset(5, 400);
  const middle = Offset(120, 600);
  final iris = botNamed('Íris');
  final editIris = EditBotRoute(EditPart.all, iris);
  final faceOfIris = EditBotRoute(EditPart.face, iris);

  double left(WidgetTester tester, Type page) => tester.getTopLeft(find.byType(page)).dx;

  /// The app at the look of the app, come to by the settings, as the owner comes.
  Future<MemoryHistory> atLook(WidgetTester tester, {Size size = phone, bool moves = true}) async {
    final history = await showApp(tester, client: bento(), size: size, moves: moves);
    for (final place in [FixedRoute.settings, FixedRoute.look]) {
      tester.router.go(place, beside: size != phone);
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      await tester.pump();
    }
    return history;
  }

  /// A finger that goes [by] in small steps, slowly, and stays down.
  Future<TestGesture> pull(WidgetTester tester, Offset from, Offset by, {int steps = 20, int stepMs = 30}) async {
    final finger = await tester.startGesture(from);
    for (var i = 1; i <= steps; i++) {
      await finger.moveTo(from + by * (i / steps), timeStamp: Duration(milliseconds: i * stepMs));
      await tester.pump(Duration(milliseconds: stepMs));
    }
    return finger;
  }

  /// Lets go after it stood still, so that only where it is counts.
  Future<void> letGo(WidgetTester tester, TestGesture finger) async {
    for (var i = 0; i < 4; i++) {
      await finger.moveBy(Offset(0, i.isEven ? 0.5 : -0.5), timeStamp: Duration(milliseconds: 5000 + i * 10));
    }
    await finger.up(timeStamp: const Duration(milliseconds: 5040));
    await tester.pump();
  }

  Future<void> settles(WidgetTester tester) async {
    for (var i = 0; i < 70; i++) {
      await tester.pump(const Duration(milliseconds: 16));
    }
  }

  group('a drag', () {
    testWidgets('takes the page with the finger, and shows the one below, slower', (tester) async {
      await atLook(tester);
      expect(find.byType(SettingsScreen), findsNothing);
      final finger = await pull(tester, edge, const Offset(100, 0));
      expect(left(tester, LookScreen), moreOrLessEquals(100, epsilon: 0.5));
      final below = left(tester, SettingsScreen);
      expect(below, inExclusiveRange(-0.3 * phone.width, 0));
      await finger.moveBy(const Offset(100, 0));
      await tester.pump();
      expect(left(tester, LookScreen), moreOrLessEquals(200, epsilon: 0.5));
      expect(left(tester, SettingsScreen) - below, inExclusiveRange(5, 95));
      await letGo(tester, finger);
      await settles(tester);
    }, variant: iOS);

    testWidgets('past half goes back, by the way of the arrow', (tester) async {
      final history = await atLook(tester);
      expect(history.length, 3);
      await letGo(tester, await pull(tester, edge, const Offset(230, 0)));
      expect(tester.router.value, FixedRoute.look, reason: 'it goes when the page is out of sight');
      await settles(tester);
      expect((tester.router.value, history.length), (FixedRoute.settings, 2));
      expect(find.byType(LookScreen), findsNothing);
      expect(left(tester, SettingsScreen), 0);
    }, variant: iOS);

    testWidgets('that ends before half leaves the page as it was, and hides the one below again', (tester) async {
      await atLook(tester);
      final page = tester.element(find.byType(LookScreen));
      await letGo(tester, await pull(tester, edge, const Offset(150, 0)));
      await settles(tester);
      expect(tester.router.value, FixedRoute.look);
      expect(tester.element(find.byType(LookScreen)), same(page));
      expect(left(tester, LookScreen), 0);
      expect(find.byType(SettingsScreen), findsNothing);
    }, variant: iOS);

    testWidgets('that is a quick flick goes back from before half, and one the other way stays from after it', (
      tester,
    ) async {
      await atLook(tester);
      final flick = await pull(tester, edge, const Offset(90, 0), steps: 6, stepMs: 10);
      await flick.up(timeStamp: const Duration(milliseconds: 61));
      await settles(tester);
      expect(tester.router.value, FixedRoute.settings);

      tester.router.go(FixedRoute.look, beside: false);
      await settles(tester);
      final back = await pull(tester, edge, const Offset(300, 0));
      for (var i = 1; i <= 6; i++) {
        await back.moveBy(const Offset(-15, 0), timeStamp: Duration(milliseconds: 600 + i * 10));
      }
      await back.up(timeStamp: const Duration(milliseconds: 661));
      await settles(tester);
      expect(tester.router.value, FixedRoute.look);
    }, variant: iOS);

    testWidgets('begins inside the content too, and never to the other side', (tester) async {
      await atLook(tester);
      final other = await pull(tester, const Offset(300, 600), const Offset(-200, 0));
      expect(left(tester, LookScreen), 0);
      expect(find.byType(SettingsScreen), findsNothing);
      await letGo(tester, other);
      await letGo(tester, await pull(tester, middle, const Offset(230, 0)));
      await settles(tester);
      expect(tester.router.value, FixedRoute.settings);
    }, variant: iOS);

    testWidgets('can be taken again while the page settles, either way', (tester) async {
      await atLook(tester);
      await letGo(tester, await pull(tester, edge, const Offset(230, 0)));
      await tester.pump(const Duration(milliseconds: 60));
      final at = left(tester, LookScreen);
      expect(at, inExclusiveRange(230, phone.width));
      final finger = await tester.startGesture(const Offset(20, 300));
      await finger.moveBy(const Offset(25, 0));
      await tester.pump();
      final held = left(tester, LookScreen);
      expect(held, greaterThan(at));
      await tester.pump(const Duration(milliseconds: 500));
      expect(left(tester, LookScreen), held, reason: 'the finger holds it');
      await finger.moveBy(const Offset(-330, 0));
      await letGo(tester, finger);
      await settles(tester);
      expect((tester.router.value, left(tester, LookScreen)), (FixedRoute.look, 0));
      expect(find.byType(SettingsScreen), findsNothing);
    }, variant: iOS);

    testWidgets('that the app goes elsewhere under breaks nothing', (tester) async {
      await atLook(tester);
      final finger = await pull(tester, edge, const Offset(100, 0));
      tester.router.go(const TalkRoute(talkId), beside: false);
      await tester.pump();
      await finger.moveBy(const Offset(100, 0));
      await letGo(tester, finger);
      await settles(tester);
      expect((tester.router.value, left(tester, TalkScreen)), (const TalkRoute(talkId), 0));
      expect(tester.takeException(), isNull);
    }, variant: iOS);

    testWidgets('builds nothing at each step', (tester) async {
      await atLook(tester);
      final finger = await pull(tester, edge, const Offset(60, 0));
      await finger.moveBy(const Offset(40, 0));
      final rebuilt = await rebuiltBy(tester, () {});
      expect(left(tester, LookScreen), moreOrLessEquals(100, epsilon: 0.5));
      expect(rebuilt, isEmpty);
      await letGo(tester, finger);
      await settles(tester);
    }, variant: iOS);

    testWidgets('with less motion moves the page alone, which then is where it goes at once', (tester) async {
      await atLook(tester, moves: false);
      final finger = await pull(tester, edge, const Offset(230, 0));
      expect((left(tester, LookScreen), left(tester, SettingsScreen)), (230, 0));
      await letGo(tester, finger);
      await tester.pump();
      expect(tester.router.value, FixedRoute.settings);
    }, variant: iOS);
  });

  group('something else takes the finger:', () {
    final code = aMessage('m1', channel: 'c1', bot: 'bento', text: '```\n${'abc ' * 80}\n```\n\n${'linha\n\n' * 60}');
    Future<void> atTalk(WidgetTester tester) async {
      await openTalk(tester, bento(messages: [code]), at: '#/');
      await goTo(tester, 'c1');
      await steady(tester);
    }

    testWidgets('a scroll up or down', (tester) async {
      await atTalk(tester);
      final position = tester
          .state<ScrollableState>(find.descendant(of: find.byType(TalkScreen), matching: find.byType(Scrollable)).first)
          .position;
      final was = position.pixels;
      final finger = await pull(tester, const Offset(100, 300), const Offset(0, 150), steps: 3);
      await finger.moveBy(const Offset(200, 0), timeStamp: const Duration(milliseconds: 120));
      await tester.pump();
      expect(position.pixels, isNot(was));
      expect(left(tester, TalkScreen), 0);
      await letGo(tester, finger);
      await tester.pumpAndSettle();
      expect(tester.router.value, const TalkRoute(talkId));
    }, variant: iOS);

    testWidgets('what scrolls to the side', (tester) async {
      await atTalk(tester);
      await tester.dragFrom(const Offset(100, 300), const Offset(0, 9000));
      await tester.pumpAndSettle();
      final box = find.byType(ScrollBox);
      final finger = await pull(tester, tester.getTopLeft(box) + const Offset(20, 12), const Offset(230, 0));
      expect(left(tester, TalkScreen), 0);
      await letGo(tester, finger);
      await tester.pumpAndSettle();
      expect(tester.router.value, const TalkRoute(talkId));
    }, variant: iOS);

    testWidgets('a text that is being selected, and the ends of a selection', (tester) async {
      await atTalk(tester);
      final word = tester.getTopLeft(find.textContaining('linha', findRichText: true).last) + const Offset(15, 10);
      final finger = await tester.startGesture(word);
      await tester.pump(const Duration(milliseconds: 600));
      await finger.moveBy(const Offset(230, 0));
      await tester.pump();
      expect(left(tester, TalkScreen), 0);
      await finger.up();
      await tester.pumpAndSettle();
      expect(tester.router.value, const TalkRoute(talkId));

      final handles = find.byWidgetPredicate(
        (widget) => widget is CustomPaint && '${widget.painter.runtimeType}' == '_HandlePainter',
      );
      expect(handles, findsWidgets);
      // A finger does not have to be right on it.
      const beside = Offset(12, 0);
      final handle = await pull(tester, tester.getCenter(handles.first) + beside, const Offset(230, 0));
      expect(left(tester, TalkScreen), 0);
      await letGo(tester, handle);
      await tester.pumpAndSettle();
      expect(tester.router.value, const TalkRoute(talkId));
    }, variant: iOS);

    testWidgets('but a text that is only touched lets the page go', (tester) async {
      await atTalk(tester);
      final word = tester.getTopLeft(find.textContaining('linha', findRichText: true).last) + const Offset(15, 10);
      await letGo(tester, await pull(tester, word, const Offset(230, 0)));
      await tester.pumpAndSettle();
      expect(tester.router.value, FixedRoute.home);
    }, variant: iOS);

    testWidgets('a field', (tester) async {
      await atTalk(tester);
      await tester.enterText(find.byType(EditableText), 'uma linha que ainda não foi enviada');
      await tester.pumpAndSettle();
      final finger = await pull(
        tester,
        tester.getTopLeft(find.byType(EditableText)) + const Offset(10, 10),
        const Offset(230, 0),
      );
      expect(left(tester, TalkScreen), 0);
      await letGo(tester, finger);
      await tester.pumpAndSettle();
      expect(tester.router.value, const TalkRoute(talkId));
    }, variant: iOS);
  });

  group('nothing is dragged', () {
    testWidgets('where no arrow is', (tester) async {
      await showApp(tester, client: bento());
      for (final place in [FixedRoute.home, FixedRoute.settings]) {
        if (place != FixedRoute.home) tester.router.go(place, beside: false);
        await tester.pumpAndSettle();
        await letGo(tester, await pull(tester, edge, const Offset(300, 0)));
        await tester.pumpAndSettle();
        expect(tester.router.value, place);
      }
    }, variant: iOS);

    testWidgets('where the list is beside the page, also with an arrow', (tester) async {
      await showApp(tester, client: FakeClient(oficina()), size: halves, at: editIris.hash);
      expect(find.byType(BackArrow), findsOneWidget);
      final was = left(tester, EditBotScreen);
      final finger = await pull(tester, Offset(was + 5, 600), const Offset(300, 0));
      expect(left(tester, EditBotScreen), was);
      await letGo(tester, finger);
      await tester.pumpAndSettle();
      expect(tester.router.value, editIris);
    }, variant: iOS);

    testWidgets('on another system', (tester) async {
      await atLook(tester);
      final finger = await pull(tester, edge, const Offset(300, 0));
      expect(left(tester, LookScreen), 0);
      await letGo(tester, finger);
      await settles(tester);
      expect(tester.router.value, FixedRoute.look);
      expect(await tester.binding.handlePopRoute(), isTrue);
      await settles(tester);
      expect(tester.router.value, FixedRoute.settings);
    }, variant: others);
  });

  group('the page below', () {
    testWidgets('is built only while a finger drags, in its real place, and is there when the page has gone', (
      tester,
    ) async {
      final client = FakeClient(oficina());
      await showApp(tester, client: client, at: editIris.hash);
      ScrollPosition scroll() => tester
          .state<ScrollableState>(
            find.descendant(of: find.byType(EditBotScreen), matching: find.byType(Scrollable)).first,
          )
          .position;
      await tester.dragFrom(const Offset(8, 600), const Offset(0, -150));
      await tester.pumpAndSettle();
      final was = scroll().pixels;
      expect(was, greaterThan(50));
      tester.router.go(faceOfIris, beside: false);
      await tester.pumpAndSettle();
      expect(find.byType(EditBotScreen, skipOffstage: false), findsNothing);

      final finger = await pull(tester, edge, const Offset(100, 0));
      expect(scroll().pixels, was);
      await finger.moveBy(const Offset(-90, 0));
      await letGo(tester, finger);
      await tester.pumpAndSettle();
      expect(find.byType(EditBotScreen, skipOffstage: false), findsNothing);
      expect(find.byType(BotFaceScreen), findsOneWidget);

      await letGo(tester, await pull(tester, edge, const Offset(230, 0)));
      await tester.pumpAndSettle();
      expect(tester.router.value, editIris);
      expect((scroll().pixels, left(tester, EditBotScreen)), (was, 0));
    }, variant: iOS);

    testWidgets('takes no focus from the page that a finger drags', (tester) async {
      await showApp(tester, client: FakeClient(oficina()), at: faceOfIris.hash);
      final focused = FocusManager.instance.primaryFocus;
      expect(focused?.debugLabel, 'the title of the page');
      final finger = await pull(tester, edge, const Offset(100, 0));
      expect(find.byType(EditBotScreen), findsOneWidget);
      expect(FocusManager.instance.primaryFocus, same(focused));
      await letGo(tester, finger);
      await tester.pumpAndSettle();
      expect(FocusManager.instance.primaryFocus, same(focused));
    }, variant: iOS);

    testWidgets('opened anew begins at its start', (tester) async {
      await showApp(tester, client: FakeClient(oficina()), at: editIris.hash);
      ScrollPosition scroll() => tester
          .state<ScrollableState>(
            find.descendant(of: find.byType(EditBotScreen), matching: find.byType(Scrollable)).first,
          )
          .position;
      await tester.dragFrom(const Offset(8, 600), const Offset(0, -150));
      await tester.pumpAndSettle();
      expect(scroll().pixels, greaterThan(50));
      tester.router.up();
      await tester.pumpAndSettle();
      tester.router.go(editIris, beside: false);
      await tester.pumpAndSettle();
      expect(scroll().pixels, 0);
    }, variant: iOS);
  });

  testWidgets('a text that was not sent is still there', (tester) async {
    await openTalk(tester, bento(), at: '#/');
    await goTo(tester, 'c1');
    await tester.enterText(find.byType(EditableText), 'ainda não');
    await tester.pumpAndSettle();
    // A drag that is taken back leaves the owner writing.
    await letGo(tester, await pull(tester, edge, const Offset(60, 0), steps: 3, stepMs: 16));
    await tester.pumpAndSettle();
    expect(tester.state<EditableTextState>(find.byType(EditableText)).widget.focusNode.hasFocus, isTrue);
    await letGo(tester, await pull(tester, edge, const Offset(230, 0)));
    await tester.pumpAndSettle();
    expect(find.byType(HomeScreen), findsOneWidget);
    expect(wouldLose(tester), isTrue);
    await goTo(tester, 'c1');
    expect(find.text('ainda não'), findsOneWidget);
  }, variant: iOS);

  testWidgets('an arrow that asks first asks, and the page is in its place again', (tester) async {
    var asked = 0;
    final swipe = SwipeBack(
      tester,
      mayBegin: () => true,
      onBegin: () => true,
      onBack: () {
        BackArrow.under(tester.element(find.byType(PageFrame)))!();
        return false;
      },
      onStays: () {},
    );
    await showWidget(
      tester,
      swipe.around(
        reduced: false,
        child: swipe.layer(
          isBelow: false,
          child: PageFrame(title: 'Uma', back: 'Voltar', onBack: () => asked++, child: const SizedBox(height: 100)),
        ),
      ),
    );
    await letGo(tester, await pull(tester, edge, const Offset(230, 0)));
    await tester.pumpAndSettle();
    expect((asked, left(tester, PageFrame)), (1, 0));
    await tester.pumpWidget(const SizedBox());
    swipe.dispose();
  }, variant: iOS);
}
