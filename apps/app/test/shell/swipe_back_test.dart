import 'package:app/routes/history_memory.dart';
import 'package:app/routes/route.dart';
import 'package:app/screens/bot_face/bot_face_screen.dart';
import 'package:app/screens/edit_bot/edit_bot_screen.dart';
import 'package:app/screens/home/home_screen.dart';
import 'package:app/screens/home/talk_row.dart';
import 'package:app/screens/look/look_screen.dart';
import 'package:app/screens/new_bot/guided_bot.dart';
import 'package:app/screens/panel/panel_screen.dart';
import 'package:app/screens/settings/settings_screen.dart';
import 'package:app/screens/talk/talk_header.dart';
import 'package:app/screens/talk/talk_screen.dart';
import 'package:app/shell/menus.dart';
import 'package:app/shell/places.dart';
import 'package:app/shell/swipe_back.dart';
import 'package:app/ui/moved.dart';
import 'package:app/ui/page_frame.dart';
import 'package:app/ui/press.dart';
import 'package:app/ui/scroll_box.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../screens/bots_kit.dart' show Served, nobody, oficina, settle;
import '../screens/talk/talk_kit.dart';
import '../screens/update_kit.dart' show held;

/// On iOS a page goes back under the finger.
void main() {
  setUpAll(loadFonts);
  const iOS = TargetPlatformVariant({TargetPlatform.iOS});
  const others = TargetPlatformVariant({TargetPlatform.android, TargetPlatform.macOS, TargetPlatform.linux});
  const edge = Offset(5, 400);
  const inside = Offset(63, 600);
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

    testWidgets('past a little more than a quarter goes back, by the way of the arrow', (tester) async {
      final history = await atLook(tester);
      expect(history.length, 3);
      await letGo(tester, await pull(tester, edge, Offset(phone.width * 0.28 + 4, 0)));
      expect(tester.router.value, FixedRoute.look, reason: 'it goes when the page is out of sight');
      await settles(tester);
      expect((tester.router.value, history.length), (FixedRoute.settings, 2));
      expect(find.byType(LookScreen), findsNothing);
      expect(left(tester, SettingsScreen), 0);
    }, variant: iOS);

    testWidgets('that ends before that leaves the page as it was, and hides the one below again', (tester) async {
      await atLook(tester);
      final page = tester.element(find.byType(LookScreen));
      await letGo(tester, await pull(tester, edge, Offset(phone.width * 0.28 - 4, 0)));
      await settles(tester);
      expect(tester.router.value, FixedRoute.look);
      expect(tester.element(find.byType(LookScreen)), same(page));
      expect(left(tester, LookScreen), 0);
      expect(find.byType(SettingsScreen), findsNothing);
    }, variant: iOS);

    testWidgets('that is a quick flick goes back from before that, and one the other way stays from after it', (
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

    testWidgets('begins near the edge, and never to the other side', (tester) async {
      await atLook(tester);
      for (final (from, by) in [(inside, 230.0), (const Offset(300, 600), -200.0), (const Offset(60, 600), -50.0)]) {
        final other = await pull(tester, from, Offset(by, 0));
        expect(left(tester, LookScreen), 0, reason: '$from');
        expect(find.byType(SettingsScreen), findsNothing);
        await letGo(tester, other);
      }
      await letGo(tester, await pull(tester, const Offset(61, 600), const Offset(230, 0)));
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

    testWidgets('ends where it was going when a finger only touches the page on its way', (tester) async {
      await atLook(tester);
      final flick = await pull(tester, edge, const Offset(90, 0), steps: 6, stepMs: 10);
      await flick.up(timeStamp: const Duration(milliseconds: 61));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 16));
      expect(left(tester, LookScreen), lessThan(phone.width / 2));
      final touch = await tester.startGesture(const Offset(300, 400));
      await touch.moveBy(const Offset(-3, 2));
      await touch.up();
      await settles(tester);
      expect(tester.router.value, FixedRoute.settings, reason: 'it was going back');

      tester.router.go(FixedRoute.look, beside: false);
      await settles(tester);
      final back = await pull(tester, edge, const Offset(300, 0));
      for (var i = 1; i <= 6; i++) {
        await back.moveBy(const Offset(-10, 0), timeStamp: Duration(milliseconds: 600 + i * 10));
      }
      await back.up(timeStamp: const Duration(milliseconds: 661));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 16));
      expect(left(tester, LookScreen), greaterThan(phone.width / 2));
      await tester.tapAt(const Offset(300, 400));
      await settles(tester);
      expect((tester.router.value, left(tester, LookScreen)), (FixedRoute.look, 0), reason: 'it was coming back');
    }, variant: iOS);

    testWidgets('leaves a finger nothing to press until the page is in its place', (tester) async {
      await showApp(tester, client: bento(), at: '#/c/c1', moves: true);
      await settles(tester);
      final actions = find.byWidgetPredicate(
        (widget) => widget is Press && widget.focusNode?.debugLabel == 'the actions of a conversation',
      );
      await letGo(tester, await pull(tester, edge, const Offset(60, 0)));
      await tester.pump(const Duration(milliseconds: 100));
      expect(left(tester, TalkScreen), greaterThan(0));
      await tester.tap(actions, warnIfMissed: false);
      await settles(tester);
      expect((tester.router.value, left(tester, TalkScreen)), (const TalkRoute(talkId), 0));
      await tester.tap(actions);
      await settles(tester);
      await tester.tap(find.text('Editar Bento'));
      await settles(tester);
      expect(tester.router.value, isA<EditBotRoute>());
    }, variant: iOS);

    testWidgets('ends when the window gets room for the list beside the page', (tester) async {
      await showApp(tester, client: FakeClient(oficina()), at: faceOfIris.hash);
      final finger = await pull(tester, edge, const Offset(100, 0));
      expect(find.byType(EditBotScreen), findsOneWidget);
      resize(tester, halves);
      await tester.pumpAndSettle();
      final place = left(tester, BotFaceScreen);
      expect(place, halves.width / 2);
      expect(find.byType(EditBotScreen, skipOffstage: false), findsNothing);
      await finger.moveBy(const Offset(200, 0));
      await letGo(tester, finger);
      await tester.pumpAndSettle();
      expect((tester.router.value, left(tester, BotFaceScreen)), (faceOfIris, place));
      expect(tester.takeException(), isNull);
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
      await showApp(tester, client: client, at: editIris.hash, size: const Size(390, 560));
      ScrollPosition scroll() => tester
          .state<ScrollableState>(
            find.descendant(of: find.byType(EditBotScreen), matching: find.byType(Scrollable)).first,
          )
          .position;
      await tester.dragFrom(const Offset(8, 400), const Offset(0, -150));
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

      final gone = await pull(tester, edge, const Offset(230, 0));
      final below = tester.element(find.byType(EditBotScreen));
      await letGo(tester, gone);
      await tester.pumpAndSettle();
      expect(tester.router.value, editIris);
      expect((scroll().pixels, left(tester, EditBotScreen)), (was, 0));
      expect(tester.element(find.byType(EditBotScreen)), same(below));
    }, variant: iOS);

    testWidgets('takes no focus from the page that a finger drags', (tester) async {
      await showApp(tester, client: FakeClient(oficina()), at: faceOfIris.hash);
      final focused = FocusManager.instance.primaryFocus;
      expect(focused?.debugLabel, 'the title of the page');
      final finger = await pull(tester, edge, const Offset(100, 0));
      expect(find.byType(EditBotScreen), findsOneWidget);
      expect(FocusManager.instance.primaryFocus, same(focused));
      // Not by the keyboard either.
      final below = tester.element(find.byType(EditBotScreen));
      final nodes = FocusManager.instance.rootScope.descendants.where((node) {
        var isBelow = false;
        node.context?.visitAncestorElements((each) => !(isBelow = each == below));
        return isBelow;
      });
      expect(nodes, isNotEmpty);
      expect(nodes.where((node) => node.canRequestFocus), isEmpty);
      await letGo(tester, finger);
      await tester.pumpAndSettle();
      expect(FocusManager.instance.primaryFocus, same(focused));
    }, variant: iOS);

    testWidgets('opened anew begins at its start', (tester) async {
      await showApp(tester, client: FakeClient(oficina()), at: editIris.hash, size: const Size(390, 560));
      ScrollPosition scroll() => tester
          .state<ScrollableState>(
            find.descendant(of: find.byType(EditBotScreen), matching: find.byType(Scrollable)).first,
          )
          .position;
      await tester.dragFrom(const Offset(8, 400), const Offset(0, -150));
      await tester.pumpAndSettle();
      expect(scroll().pixels, greaterThan(50));
      tester.router.up();
      await tester.pumpAndSettle();
      tester.router.go(editIris, beside: false);
      await tester.pumpAndSettle();
      expect(scroll().pixels, 0);
    }, variant: iOS);
  });

  group('a page that is only looked at', () {
    const its = ChannelId('talk-Íris');
    final talkOfIris = EditBotRoute(EditPart.all, iris, back: its);
    // No text is there, which would take the focus.
    const header = Offset(55, 12);
    // Every page there is: a new fixed one comes by itself.
    final pages = <AppRoute>[
      for (final place in FixedRoute.values)
        if (place != FixedRoute.home && place != FixedRoute.settings) place,
      const TalkRoute(its),
      const EditChannelRoute(ChannelId('suporte')),
      talkOfIris,
      talkOfIris.at(EditPart.face),
      talkOfIris.at(EditPart.folder),
      faceOfIris,
      const TaskRoute(TaskId('t1')),
      const RoutineRoute(RoutineId('r1')),
      const EditRoutineRoute(RoutineId('r1')),
      const NewRoutineRoute(),
    ];

    /// The app at [page], come to from the home by each page above it, and then something new in every conversation.
    Future<Served> at(WidgetTester tester, AppRoute page) async {
      final state = oficina(
        devices: 2,
        bots: [
          bot('Íris', job: 'Alertas'),
          bot('Vega', job: 'Fotos', folderNotice: leftIn('fotos')),
        ],
      ).copyWith(update: held());
      final request = push(bot: iris.value, channel: its.value);
      final served = Served(
        state.copyWith(
          histories: {
            for (final channel in state.channels)
              channel.channelId: aState(
                channels: [channel],
                messages: [aMessage('m-${channel.channelId.value}', channel: channel.channelId.value, bot: iris.value)],
              ).histories.values.single,
          },
        ),
      );
      expect(served.client.state.channels.map((channel) => channel.channelId), contains(its));
      await showApp(tester, client: served.client);
      final way = [page];
      while (way.first.parent != FixedRoute.home) {
        way.insert(0, way.first.parent);
      }
      for (final each in way) {
        if (each == FixedRoute.addDevice) served.client.askForLink();
        tester.router.go(each, beside: false);
        await settle(tester, served);
      }
      expect(tester.router.value, page);
      served.client.change(
        (s) => s.copyWith(
          channels: [
            for (final channel in s.channels)
              Channel(
                channelId: channel.channelId,
                name: channel.name,
                botIds: channel.botIds,
                unread: 1,
                readUpTo: null,
                lastMessage: channel.lastMessage,
              ),
          ],
          requests: [summaryAs(request)],
        ),
      );
      await settle(tester, served);
      return served;
    }

    /// What the app says to a screen reader from now on.
    List<Object?> hears(WidgetTester tester) {
      final said = <Object?>[];
      void to(Future<Object?> Function(Object?)? handler) => tester.binding.defaultBinaryMessenger
          .setMockDecodedMessageHandler<Object?>(SystemChannels.accessibility, handler);
      to((message) async {
        said.add(message);
        return null;
      });
      addTearDown(() => to(null));
      return said;
    }

    List<Type> sentSince(Served served, int before) => [
      for (final command in served.client.commands.skip(before)) command.runtimeType,
    ];
    String? focus() => FocusManager.instance.primaryFocus?.debugLabel;

    for (final page in pages) {
      testWidgets('sends nothing, takes nothing and says nothing: below ${page.hash}', (tester) async {
        final served = await at(tester, page);
        final said = hears(tester);
        final (before, had, folders) = (served.client.commands.length, focus(), served.client.state.folders);
        final finger = await pull(tester, header, const Offset(60, 0));
        await tester.pumpAndSettle();
        expect(tester.getTopLeft(find.byType(BackArrow).last).dx, greaterThan(60), reason: 'it moves');
        await letGo(tester, finger);
        await tester.pumpAndSettle();
        expect(tester.router.value, page);
        expect(sentSince(served, before), isEmpty);
        expect(focus(), had);
        expect(said, isEmpty);
        expect(served.client.state.folders, same(folders));
      }, variant: iOS);

      testWidgets('does as it comes what it does by the arrow: above ${page.hash}', (tester) async {
        final by = <(AppRoute, String?, List<Type>)>[];
        for (final drags in [false, true]) {
          final served = await at(tester, page);
          final before = served.client.commands.length;
          if (drags) {
            await letGo(tester, await pull(tester, header, const Offset(230, 0)));
          } else {
            tester.widget<BackArrow>(find.byType(BackArrow).last).onPress();
          }
          await settle(tester, served);
          by.add((tester.router.value, focus(), sentSince(served, before)));
          await tester.pumpWidget(const SizedBox());
        }
        expect(by.last.$1, isNot(page));
        expect((by.last.$1, by.last.$2, '${by.last.$3}'), (by.first.$1, by.first.$2, '${by.first.$3}'));
      }, variant: iOS);
    }

    for (final (step, page) in [(MakeStep.look, FixedRoute.botFace), (MakeStep.folder, FixedRoute.botFolder)]) {
      testWidgets('is the first bot, and comes with the focus where it was: ${step.name}', (tester) async {
        final served = Served(nobody());
        await showApp(tester, client: served.client);
        tester.router.go(FixedRoute.newBot, beside: false);
        await settle(tester, served);
        const place = PlacePick(FolderPath('Projetos/loja'), isNew: false, git: true);
        served.client.changeDraft((draft, _) => draft.copyWith(at: step, folder: const (place,)));
        await settle(tester, served);
        expect(find.byType(GuidedBot), findsOneWidget);
        tester.router.go(page, beside: false);
        await settle(tester, served);
        await letGo(tester, await pull(tester, edge, const Offset(230, 0)));
        await settle(tester, served);
        expect(tester.router.value, FixedRoute.newBot);
        expect(focus(), step == MakeStep.look ? 'more of the face' : 'folder');
      }, variant: iOS);
    }

    testWidgets('reads no message out, and does once it is the page', (tester) async {
      final client = bento();
      await showApp(
        tester,
        client: client,
        at: const EditBotRoute(EditPart.all, BotId('bento'), back: talkId).hash,
      );
      tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(
        reduceMotion: true,
        supportsAnnounce: true,
      );
      await tester.pump();
      final said = hears(tester);
      Future<void> writes(String id) async {
        client.event(
          MessageCreated(
            message: aMessage(id, channel: 'c1', bot: 'bento', text: id),
          ),
        );
        await tester.pump();
        await tester.pump(const Duration(seconds: 2));
        await tester.pump();
      }

      final finger = await pull(tester, edge, const Offset(60, 0));
      await tester.pumpAndSettle();
      await writes('m2');
      expect(said, isEmpty);
      await finger.moveBy(const Offset(170, 0));
      await letGo(tester, finger);
      await tester.pumpAndSettle();
      expect(said, isEmpty);
      await writes('m3');
      expect(said.single.toString(), contains('m3'));
    }, variant: iOS);

    testWidgets('marks what is new as read once it is the page', (tester) async {
      final client = bento();
      await showApp(
        tester,
        client: client,
        at: const EditBotRoute(EditPart.all, BotId('bento'), back: talkId).hash,
      );
      client.change(
        (s) => s.copyWith(
          channels: [
            aChannel('c1', bots: ['bento'], unread: 1),
          ],
        ),
      );
      await tester.pumpAndSettle();
      await letGo(tester, await pull(tester, edge, const Offset(60, 0)));
      await tester.pumpAndSettle();
      expect(client.commandsOf<MarkRead>(), isEmpty);
      await letGo(tester, await pull(tester, edge, const Offset(230, 0)));
      await tester.pumpAndSettle();
      expect(client.commandsOf<MarkRead>(), hasLength(1));
      expect(FocusManager.instance.primaryFocus?.debugLabel, 'the actions of a conversation');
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
    final field = FocusNode();
    final text = TextEditingController();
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
          child: PageFrame(
            title: 'Uma',
            back: 'Voltar',
            onBack: () => asked++,
            child: EditableText(
              controller: text,
              focusNode: field,
              style: const TextStyle(),
              cursorColor: const Color(0xFF000000),
              backgroundCursorColor: const Color(0xFF000000),
            ),
          ),
        ),
      ),
    );
    field.requestFocus();
    await tester.pumpAndSettle();
    expect(tester.testTextInput.isVisible, isTrue);
    await letGo(tester, await pull(tester, edge, const Offset(230, 0)));
    await tester.pump();
    expect(tester.testTextInput.isVisible, isFalse, reason: 'the keyboard goes with the page');
    await tester.pumpAndSettle();
    expect((asked, left(tester, PageFrame)), (1, 0));
    expect((field.hasFocus, tester.testTextInput.isVisible), (true, true));
    await tester.pumpWidget(const SizedBox());
    swipe.dispose();
    field.dispose();
    text.dispose();
  }, variant: iOS);

  testWidgets('the list below is not veiled when dragging back after opening by its row', (tester) async {
    await showApp(tester, client: bento(), moves: true);
    await tester.tap(find.descendant(of: find.byType(TalkRow), matching: find.text('Bento')));
    await settles(tester);
    final finger = await pull(tester, edge, const Offset(150, 0));
    expect(find.byType(HomeScreen), findsOneWidget);
    for (final element in find.byType(TalkRow).evaluate()) {
      final moved = find.descendant(of: find.byWidget(element.widget), matching: find.byType(Moved)).first;
      expect(moved, isNot(paints..rect()));
    }
    await letGo(tester, finger);
    await settles(tester);
  }, variant: iOS);

  testWidgets('a drag from the edge closes an open profile and leaves menus alone', (tester) async {
    await showApp(tester, client: bento(), at: '#/c/c1', moves: true);
    await settles(tester);
    final who = find.descendant(of: find.byType(TalkHeader), matching: find.bySemanticsLabel('Sobre Bento'));
    await tester.tap(who.hitTestable().first);
    await settles(tester);
    expect(find.byType(PanelScreen), findsOneWidget);

    // Drag short of 28% keeps the profile open.
    final short = await pull(tester, edge, Offset(phone.width * 0.28 - 10, 0));
    expect(left(tester, PanelScreen), greaterThan(0));
    expect(find.byType(TalkScreen), findsOneWidget);
    await letGo(tester, short);
    await settles(tester);
    expect(find.byType(PanelScreen), findsOneWidget);
    expect(left(tester, PanelScreen), 0);

    // Drag past 28% closes the profile and stays in the conversation.
    await letGo(tester, await pull(tester, edge, Offset(phone.width * 0.28 + 10, 0)));
    await settles(tester);
    expect(find.byType(PanelScreen), findsNothing);
    expect(tester.router.value, const TalkRoute(talkId));

    // Menus stay untouched by a drag from the edge.
    await tester.tap(find.bySemanticsLabel(t.conversation.back));
    await settles(tester);
    await tester.tap(find.byType(ActionsButton));
    await settles(tester);
    expect(find.byType(ActionsMenu), findsOneWidget);
    await letGo(tester, await pull(tester, edge, Offset(phone.width * 0.5, 0)));
    await settles(tester);
    expect(find.byType(ActionsMenu), findsOneWidget);
  }, variant: iOS);
}
