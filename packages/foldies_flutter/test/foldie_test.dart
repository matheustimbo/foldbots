import 'package:flutter/gestures.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldies_flutter/foldies_flutter.dart';
import 'package:foldies_flutter/src/engine/engine.dart';

import 'support.dart';

const second = Duration(seconds: 1);
Finder get face => find.descendant(of: find.byType(Foldie), matching: find.byType(RepaintBoundary));

void main() {
  group('a screen reader', () {
    testWidgets('finds an image named after the bot and its state', (tester) async {
      final semantics = tester.ensureSemantics();
      await tester.pumpWidget(page(foldie(still: true)));
      expect(
        tester.getSemantics(face),
        matchesSemantics(label: 'Bento, Trabalhando', isImage: true),
      );
      await tester.pumpWidget(page(foldie(state: FoldieState.awaitingApproval, still: true)));
      expect(find.bySemanticsLabel('Bento, Espera sua aprovação'), findsOneWidget);
      await tester.pumpWidget(page(foldie(name: '  ', state: FoldieState.idle, still: true)));
      expect(find.bySemanticsLabel('Bot sem nome, Livre'), findsOneWidget);
      semantics.dispose();
    });

    testWidgets('finds nothing when the name is next to it', (tester) async {
      final semantics = tester.ensureSemantics();
      await tester.pumpWidget(
        page(
          Column(
            children: [
              foldie(decorative: true, still: true),
              const FoldieStill(
                look: bento,
                state: FoldieState.idle,
                name: 'Bento',
                size: 36,
                decorative: true,
              ),
            ],
          ),
        ),
      );
      expect(find.bySemanticsLabel(RegExp('.')), findsNothing);
      semantics.dispose();
    });
  });

  group('the picture', () {
    Future<Pixels> draw(
      WidgetTester tester, {
      FoldieLook look = bento,
      FoldieState state = FoldieState.idle,
      double size = 100,
    }) async {
      await tester.pumpWidget(page(foldie(look: look, state: state, size: size, still: true)));
      await tester.pump();
      return tester.pixels(face);
    }

    testWidgets('has the bot’s colour, its folded corner in the state’s, and dark eyes', (
      tester,
    ) async {
      final folds = {
        FoldieState.idle: const Color(0xFFF7CFB9),
        FoldieState.asking: const Color(0xFFBDE384),
        FoldieState.error: const Color(0xFFEB8080),
        FoldieState.done: const Color(0xFF86CFA0),
      };
      for (final MapEntry(key: state, value: fold) in folds.entries) {
        final drawn = await draw(tester, state: state);
        expect(drawn.at(25, 70), const Color(0xFFEE9A6E), reason: '$state body');
        expect(drawn.at(71.5, 72), fold, reason: '$state fold');
        expect(drawn.at(98, 98).a, 0, reason: '$state corner');
      }
      final idle = await draw(tester);
      expect(idle.at(37, 53), const Color(0xFF18171A));
      expect((await draw(tester, state: FoldieState.paused)).at(25, 70), const Color(0xFF8B8892));
    });

    testWidgets('changes with every value of every part', (tester) async {
      final looks = [
        for (final v in FoldieShape.values) bento.copyWith(shape: v),
        for (final v in FoldiePaint.values) bento.copyWith(paint: v),
        for (final v in FoldieEyes.values) bento.copyWith(eyes: v),
        for (final v in FoldieMouth.values) bento.copyWith(mouth: v),
        for (final v in FoldieCheek.values) bento.copyWith(cheek: v),
      ].toSet();
      final seen = <int>{};
      for (final look in looks) {
        seen.add(Object.hashAll((await draw(tester, look: look)).bytes));
      }
      expect(seen, hasLength(looks.length));
    });

    testWidgets('has no mouth at 32 px and below', (tester) async {
      final smile = bento.copyWith(cheek: FoldieCheek.plain);
      final none = smile.copyWith(mouth: FoldieMouth.none);
      Future<bool> alike(double size) async {
        final a = await draw(tester, look: smile, size: size);
        return listEquals(a.bytes, (await draw(tester, look: none, size: size)).bytes);
      }

      expect(await alike(32), isTrue);
      expect(await alike(33), isFalse);
    });

    testWidgets('a still face is the one reduced motion holds', (tester) async {
      for (final state in FoldieState.values) {
        for (final size in [24.0, 36.0, 104.0]) {
          final live = await draw(tester, state: state, size: size);
          const key = ValueKey('still');
          await tester.pumpWidget(
            page(
              RepaintBoundary(
                key: key,
                child: FoldieStill(look: bento, state: state, name: 'Bento', size: size),
              ),
            ),
          );
          final still = await tester.pixels(find.byKey(key));
          expect(still.bytes, live.bytes, reason: '$state at $size');
        }
      }
    });
  });

  // A paused bot rests, so whatever moves it is what the test did.
  Future<void> rest(WidgetTester tester, Foldie avatar) async {
    await tester.pumpWidget(page(avatar));
    await tester.frames(second * 3);
    expect(tester.moving, isFalse);
  }

  testWidgets('is as big as asked, in the middle of whatever room it is given', (tester) async {
    const still = FoldieStill(look: bento, state: FoldieState.idle, name: 'Bento', size: 40);
    final painted = find.descendant(
      of: find.byType(FoldieStill),
      matching: find.byType(CustomPaint),
    );
    for (final (avatar, picture) in [(foldie(size: 40), face), (still, painted)]) {
      await tester.pumpWidget(page(avatar));
      expect(tester.getRect(picture), const Rect.fromLTWH(0, 0, 40, 40));
      await tester.pumpWidget(page(SizedBox.square(dimension: 200, child: avatar)));
      expect(tester.getRect(picture), const Rect.fromLTWH(80, 80, 40, 40));
      await tester.pumpWidget(page(ListView(children: [avatar])));
      expect(tester.getRect(picture), const Rect.fromLTWH(380, 0, 40, 40));
    }
  });

  group('touch', () {
    testWidgets('a tap moves it, and it comes to rest again', (tester) async {
      for (final size in [48.0, 200.0]) {
        await rest(tester, foldie(state: FoldieState.paused, size: size));
        await tester.tap(find.byType(Foldie));
        expect(await tester.frames(second), greaterThan(10), reason: '$size');
        await tester.frames(second * 5);
        expect(tester.moving, isFalse, reason: '$size');
      }
    });

    testWidgets('none takes no touch', (tester) async {
      await rest(tester, foldie(state: FoldieState.paused, gestures: FoldieGestures.none));
      await tester.tap(find.byType(Foldie), warnIfMissed: false);
      expect(tester.moving, isFalse);
    });

    testWidgets('a small one leaves the page its scroll and the row its tap', (tester) async {
      var taps = 0;
      final scroll = ScrollController();
      Widget list(double size) => page(
        ListView(
          controller: scroll,
          children: [
            GestureDetector(
              onTap: () => taps++,
              child: Align(child: foldie(size: size)),
            ),
            const SizedBox(height: 3000),
          ],
        ),
      );
      await tester.pumpWidget(list(48));
      await tester.tap(find.byType(Foldie));
      expect(taps, 1);
      await tester.drag(find.byType(Foldie), const Offset(0, -100));
      expect(scroll.offset, greaterThan(0));

      scroll.jumpTo(0);
      await tester.pumpWidget(list(200));
      await tester.drag(find.byType(Foldie), const Offset(0, -100));
      expect(scroll.offset, 0);
    });

    testWidgets('a long press pets it until the finger lifts', (tester) async {
      await rest(tester, foldie(state: FoldieState.paused, size: 200));
      final finger = await tester.startGesture(tester.getCenter(find.byType(Foldie)));
      await tester.pump(const Duration(milliseconds: 470));
      expect(await tester.frames(second * 4), greaterThan(200));
      await finger.up();
      await tester.frames(second * 5);
      expect(tester.moving, isFalse);
    });

    testWidgets('a drag pulls it along until the finger lifts', (tester) async {
      await rest(tester, foldie(state: FoldieState.paused, size: 200));
      final before = (await tester.pixels(face)).middle;
      final finger = await tester.startGesture(tester.getCenter(find.byType(Foldie)));
      await finger.moveBy(const Offset(60, 0));
      await tester.frames(second);
      expect((await tester.pixels(face)).middle, greaterThan(before + 5));
      await finger.up();
      await tester.frames(second * 5);
      expect((await tester.pixels(face)).middle, closeTo(before, 0.1));
    });

    testWidgets('a petted one leans with the finger, and there and back strokes it', (
      tester,
    ) async {
      final controller = FoldieController();
      await rest(
        tester,
        foldie(
          state: FoldieState.paused,
          size: 200,
          controller: controller,
          attention: FoldieAttention.none,
        ),
      );
      final finger = await tester.startGesture(tester.getCenter(find.byType(Foldie)));
      await tester.pump(const Duration(milliseconds: 500));
      await finger.moveBy(const Offset(50, 0));
      await tester.frames(second);
      final right = (await tester.pixels(face)).middle;
      expect(controller.react(FoldieReaction.stroke), isTrue, reason: 'not stroked yet');
      await tester.frames(second * 10);
      await finger.moveBy(const Offset(-100, 0));
      expect(controller.react(FoldieReaction.stroke), isFalse, reason: 'it has just played');
      await tester.frames(second * 2);
      expect((await tester.pixels(face)).middle, lessThan(right - 1));
      await finger.up();
    });

    testWidgets('a finger elsewhere is looked at until it lifts', (tester) async {
      await rest(tester, foldie(state: FoldieState.paused, size: 100));
      final before = await tester.pixels(face);
      final finger = await tester.startGesture(const Offset(400, 50));
      await tester.frames(second);
      expect((await tester.pixels(face)).bytes, isNot(before.bytes));
      await finger.up();
      await tester.frames(second * 5);
      expect(tester.moving, isFalse);
      expect((await tester.pixels(face)).middle, closeTo(before.middle, 0.1));
    });

    testWidgets('two fingers on a trackpad are no finger on the screen', (tester) async {
      await rest(tester, foldie(state: FoldieState.paused, size: 100));
      final pad = await tester.createGesture(kind: PointerDeviceKind.trackpad);
      await pad.panZoomStart(const Offset(300, 50));
      await pad.panZoomUpdate(const Offset(300, 50), pan: const Offset(0, 40));
      await pad.panZoomEnd();
      await tester.sendEventToBinding(
        const PointerScrollEvent(
          kind: PointerDeviceKind.trackpad,
          position: Offset(300, 50),
          scrollDelta: Offset(0, 40),
        ),
      );
      await tester.frames(second);
      expect(tester.moving, isFalse);
    });

    testWidgets('leaving during a long press leaves no timer', (tester) async {
      await tester.pumpWidget(page(foldie(size: 200)));
      await tester.startGesture(tester.getCenter(find.byType(Foldie)));
      await tester.pumpWidget(page(const SizedBox()));
    });
  });

  testWidgets('the mouse moves only who it is near', (tester) async {
    Future<int> after(Offset to, Foldie avatar) async {
      await tester.pumpWidget(page(const SizedBox()));
      await tester.pumpWidget(page(avatar));
      await tester.frames(second * 3);
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: const Offset(790, 590));
      await tester.frames(second * 6);
      await mouse.moveTo(to);
      final asked = await tester.frames(second);
      await mouse.removePointer();
      return asked;
    }

    const near = Offset(300, 100);
    const far = Offset(790, 580);
    final big = foldie(state: FoldieState.paused, size: 100);
    expect(await after(near, big), greaterThan(10));
    expect(await after(far, big), lessThan(3));
    final small = foldie(state: FoldieState.paused);
    expect(await after(near, small), 0);
    expect(await after(const Offset(20, 20), small), greaterThan(10));
    final row = foldie(state: FoldieState.paused, hovered: true);
    expect(await after(near, row), greaterThan(10));
  });

  testWidgets('a controller plays reactions, on the avatar that has it', (tester) async {
    final controller = FoldieController();
    expect(controller.react(FoldieReaction.tap), isFalse);
    await tester.pumpWidget(page(foldie(state: FoldieState.paused, controller: controller)));
    await tester.frames(second * 3);
    expect(tester.moving, isFalse);
    expect(controller.react(FoldieReaction.arrive), isTrue);
    expect(controller.react(FoldieReaction.arrive), isFalse);
    expect(controller.react(FoldieReaction.arrive, force: true), isTrue);
    expect(await tester.frames(second), greaterThan(10));
    await tester.pumpWidget(page(const SizedBox()));
    expect(controller.react(FoldieReaction.tap), isFalse);
  });

  testWidgets('a controller turns its eyes for a while, and drags it with the page', (
    tester,
  ) async {
    final controller = FoldieController();
    await rest(
      tester,
      foldie(
        state: FoldieState.paused,
        size: 100,
        controller: controller,
        attention: FoldieAttention.none,
      ),
    );
    final before = await tester.pixels(face);
    for (final (what, begin, end) in [
      ('lookAt', () => controller.lookAt(() => const Offset(400, 50), second), () {}),
      ('scroll', () => controller.scroll(1, 1), () => controller.scroll(0, 0)),
    ]) {
      begin();
      await tester.frames(const Duration(milliseconds: 800));
      expect((await tester.pixels(face)).bytes, isNot(before.bytes), reason: what);
      end();
      await tester.frames(second * 5);
      expect(tester.moving, isFalse, reason: what);
      expect((await tester.pixels(face)).middle, closeTo(before.middle, 0.1), reason: what);
    }
  });

  testWidgets('shows a new state where tickers are off, and then holds still', (tester) async {
    Widget muted(FoldieState state) =>
        page(TickerMode(enabled: false, child: foldie(state: state, size: 100)));
    await tester.pumpWidget(muted(FoldieState.idle));
    await tester.frames(second);
    await tester.pumpWidget(muted(FoldieState.error));
    expect(await tester.frames(second), lessThan(3));
    expect((await tester.pixels(face)).at(71.5, 72), const Color(0xFFEB8080));
  });

  testWidgets('sees a change in the very set it was given', (tester) async {
    final modifiers = <FoldieModifier>{};
    Widget held() =>
        page(foldie(state: FoldieState.idle, size: 100, modifiers: modifiers, still: true));
    await tester.pumpWidget(held());
    final awake = await tester.pixels(face);
    modifiers.add(FoldieModifier.asleep);
    await tester.pumpWidget(held());
    await tester.frames(second);
    expect((await tester.pixels(face)).bytes, isNot(awake.bytes));
  });

  testWidgets('a held modifier shows, and lets go', (tester) async {
    Foldie held(Set<FoldieModifier> modifiers) =>
        foldie(state: FoldieState.idle, size: 100, modifiers: modifiers, still: true);
    await tester.pumpWidget(page(held(const {})));
    final awake = await tester.pixels(face);
    await tester.pumpWidget(page(held(const {FoldieModifier.asleep})));
    await tester.pump();
    await tester.pump();
    expect((await tester.pixels(face)).bytes, isNot(awake.bytes));
    await tester.pumpWidget(page(held(const {})));
    await tester.pump();
    await tester.pump();
    expect((await tester.pixels(face)).bytes, awake.bytes);
  });

  test('sizes up to the study’s are small', () => expect(smallSize, 64));

  group('the strip', () {
    List<StackBot> bots(int n) => [
      for (var i = 0; i < n; i++)
        (id: '$i', name: 'Bot $i', look: bento, state: FoldieState.working),
    ];
    Widget strip(List<StackBot> bots) =>
        page(FoldieStack(bots: bots, background: const Color(0xFF0E0F11), reducedMotion: true));

    testWidgets('shows up to seven faces and counts the rest', (tester) async {
      for (final (n, faces, more) in [(3, 3, null), (7, 7, null), (9, 7, '+2'), (120, 7, '99+')]) {
        await tester.pumpWidget(strip(bots(n)));
        expect(find.byType(Foldie), findsNWidgets(faces));
        expect(find.byType(Text), more == null ? findsNothing : findsOneWidget);
        if (more != null) expect(find.text(more), findsOneWidget);
      }
    });

    testWidgets('reads as one group of names and states, and the count in words', (tester) async {
      final semantics = tester.ensureSemantics();
      const first = (id: 'a', name: 'Íris', look: bento, state: FoldieState.asking);
      await tester.pumpWidget(strip([first, ...bots(9).skip(1)]));
      expect(
        find.bySemanticsLabel(
          'Bots em atividade: Íris, Faz uma pergunta; Bot 1, Trabalhando; Bot 2, Trabalhando; '
          'Bot 3, Trabalhando; Bot 4, Trabalhando; Bot 5, Trabalhando; Bot 6, Trabalhando',
        ),
        findsOneWidget,
      );
      expect(find.bySemanticsLabel('e mais 2 bots'), findsOneWidget);
      expect(find.bySemanticsLabel(RegExp('^Bento')), findsNothing);
      semantics.dispose();
    });
  });
}
