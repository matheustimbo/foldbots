import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldies_flutter/foldies_flutter.dart';
import 'package:foldies_flutter/src/loop.dart';

import 'support.dart';

const second = Duration(seconds: 1);

/// Thinking sways without a pause.
Foldie swaying() => foldie(state: FoldieState.thinking);

/// Something the loop moves for ever, or that throws.
class Mover implements Animated {
  Mover({this.breaks = false});

  final bool breaks;
  int steps = 0;

  @override
  bool get onScreen => true;
  @override
  Offset get center => Offset.zero;
  @override
  double get pointerReach => 0;

  @override
  double step(double now, double dt) {
    if (breaks) throw StateError('broken avatar');
    steps++;
    return now;
  }
}

void main() {
  testWidgets('moves without building anything', (tester) async {
    await tester.pumpWidget(page(swaying()));
    await tester.pump();
    var builds = 0;
    debugOnRebuildDirtyWidget = (_, _) => builds++;
    final asked = await tester.frames(second);
    debugOnRebuildDirtyWidget = null;
    expect(asked, greaterThan(50));
    expect(builds, 0);
  });

  testWidgets('a screen of still faces costs no frame, whatever the pointer does', (tester) async {
    await tester.pumpWidget(
      page(
        Wrap(
          children: [
            for (final state in FoldieState.values) ...[
              foldie(state: state, still: true, size: 100),
              foldie(state: state, still: true),
              FoldieStill(look: bento, state: state, name: 'Bento', size: 36),
            ],
          ],
        ),
      ),
    );
    await tester.pump();
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: const Offset(700, 500));
    await tester.pump();
    await mouse.moveTo(const Offset(690, 500));
    expect(await tester.frames(second * 5), 0);
  });

  testWidgets('holds still when the system asks for reduced motion', (tester) async {
    for (final media in [
      const MediaQueryData(size: Size(800, 600), disableAnimations: true),
      const MediaQueryData(size: Size(800, 600), reduceMotion: true),
    ]) {
      Widget asked(MediaQueryData data) => page(MediaQuery(data: data, child: swaying()));
      await tester.pumpWidget(asked(const MediaQueryData(size: Size(800, 600))));
      expect(await tester.frames(second), greaterThan(50));
      await tester.pumpWidget(asked(media));
      await tester.pump(second);
      expect(await tester.frames(second), 0);
    }
  });

  testWidgets('sleeps between the motions of a state and between blinks', (tester) async {
    // At this size an idle bot looks aside for under 2 of every 9 s and blinks for 120 ms.
    await tester.pumpWidget(page(foldie(state: FoldieState.idle)));
    final asked = await tester.frames(second * 27);
    expect(asked, greaterThan(100));
    expect(asked, lessThan(27 * 60 ~/ 2));
    // A paused one closes its eyes and does nothing.
    await tester.pumpWidget(page(foldie(state: FoldieState.paused)));
    await tester.frames(second * 3);
    expect(await tester.frames(second * 20), 0);
  });

  group('stops', () {
    testWidgets('off the screen, in a lazy list and in a plain scroll view', (tester) async {
      for (final lazy in [true, false]) {
        final scroll = ScrollController();
        final children = [swaying(), const SizedBox(height: 3000)];
        await tester.pumpWidget(
          page(
            lazy
                ? ListView(key: UniqueKey(), controller: scroll, children: children)
                : SingleChildScrollView(
                    key: UniqueKey(),
                    controller: scroll,
                    child: Column(children: children),
                  ),
          ),
        );
        expect(await tester.frames(second), greaterThan(50), reason: 'lazy $lazy');
        // 100 px past the edge, where a lazy list still keeps it.
        scroll.jumpTo(148);
        await tester.frames(second);
        expect(find.byType(Foldie, skipOffstage: false), findsOneWidget);
        expect(await tester.frames(second), 0, reason: 'lazy $lazy');
        scroll.jumpTo(0);
        await tester.pump();
        expect(await tester.frames(second), greaterThan(50), reason: 'lazy $lazy');
      }
    });

    testWidgets('where a parent hides it, and goes on when it is back', (tester) async {
      final hidden = ValueNotifier(false);
      for (final hide in <Widget Function(bool, Widget)>[
        (on, child) => Offstage(offstage: on, child: child),
        (on, child) => TickerMode(enabled: !on, child: child),
        (on, child) => Opacity(opacity: on ? 0 : 1, child: child),
        (on, child) => IndexedStack(index: on ? 1 : 0, children: [child, const SizedBox()]),
      ]) {
        hidden.value = false;
        await tester.pumpWidget(
          page(
            ValueListenableBuilder(
              key: UniqueKey(),
              valueListenable: hidden,
              builder: (_, on, child) => hide(on, child!),
              child: swaying(),
            ),
          ),
        );
        expect(await tester.frames(second), greaterThan(50));
        hidden.value = true;
        await tester.frames(second);
        expect(await tester.frames(second), 0, reason: '$hide');
        hidden.value = false;
        await tester.pump();
        expect(await tester.frames(second), greaterThan(50), reason: '$hide');
      }
    });

    testWidgets('while the app is hidden', (tester) async {
      await tester.pumpWidget(page(swaying()));
      await tester.frames(second);
      final binding = tester.binding;
      for (final state in [AppLifecycleState.inactive, AppLifecycleState.hidden]) {
        binding.handleAppLifecycleStateChanged(state);
      }
      expect(binding.framesEnabled, isFalse);
      await tester.pump(second);
      expect(await tester.frames(second), 0);
      for (final state in [AppLifecycleState.inactive, AppLifecycleState.resumed]) {
        binding.handleAppLifecycleStateChanged(state);
      }
      expect(await tester.frames(second), greaterThan(50));
    });

    testWidgets('when the last avatar leaves', (tester) async {
      await tester.pumpWidget(page(swaying()));
      await tester.frames(second);
      await tester.pumpWidget(page(const SizedBox()));
      await tester.pump();
      expect(await tester.frames(second), 0);
    });
  });

  testWidgets('an avatar that throws stops alone, and is reported once', (tester) async {
    final (good, bad) = (Mover(), Mover(breaks: true));
    await tester.pumpWidget(page(const SizedBox()));
    FoldieLoop.instance
      ..add(bad)
      ..add(good);
    addTearDown(() {
      FoldieLoop.instance
        ..remove(bad)
        ..remove(good);
    });
    tester.binding.scheduleFrame();
    await tester.frames(second);
    expect(tester.takeException(), isStateError);
    FoldieLoop.instance.wake(bad);
    await tester.frames(second);
    expect(tester.takeException(), isNull);
    expect(good.steps, greaterThan(100));
    FoldieLoop.instance
      ..remove(bad)
      ..remove(good);
  });
}
