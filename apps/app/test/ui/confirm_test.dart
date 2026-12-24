import 'package:app/ui/answer.dart';
import 'package:app/ui/asking.dart';
import 'package:app/ui/confirm.dart';
import 'package:app/ui/still.dart';
import 'package:app/words/words.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../app_kit.dart';

/// The rule for what cannot be taken back, as `confirm.test.tsx` holds it for the React app.
void main() {
  late int done;
  late double low;
  late String of;
  late Key key;
  late bool loses;
  late StateSetter change;
  late FocusNode field;
  final outer = <LogicalKeyboardKey>[];

  Future<void> show(WidgetTester tester, {bool standing = false}) async {
    (done, low, of, key, loses) = (0, 0, 'a request', const ValueKey(1), true);
    outer.clear();
    field = FocusNode();
    addTearDown(field.dispose);
    await showWidget(
      tester,
      Focus(
        onKeyEvent: (_, event) {
          if (event is KeyDownEvent) outer.add(event.logicalKey);
          return KeyEventResult.ignored;
        },
        child: StatefulBuilder(
          builder: (context, setState) {
            change = setState;
            return Column(
              children: [
                SizedBox(height: 100 + low),
                Confirm(
                  key: key,
                  of: of,
                  says: 'Negar',
                  does: 'O bot segue sem isso.',
                  loses: () => loses,
                  onConfirm: () => done++,
                ),
                GestureDetector(onTap: () {}, child: const Text('Outro')),
                TextFieldForTest(field),
              ],
            );
          },
        ),
      ),
    );
  }

  final button = find.byType(Confirm);
  bool asks(WidgetTester tester) =>
      tester.widget<Opacity>(find.descendant(of: button, matching: find.byType(Opacity)).first).opacity < 1 ||
      visible(tester, 'Negar?');

  /// Until a press counts.
  Future<void> later(WidgetTester tester) async {
    // One frame has the question, and the next one begins once it is on screen.
    await tester.pump();
    await tester.pump();
    await tester.pump(answerGuard);
  }

  final ways = <String, Future<void> Function(WidgetTester)>{
    'a finger': (tester) => tester.tap(button),
    'a mouse': (tester) => tester.tap(button, kind: PointerDeviceKind.mouse),
    'Enter': (tester) async {
      focusIn(tester, button);
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    },
    'Space': (tester) async {
      focusIn(tester, button);
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.space);
    },
    'a screen reader': (tester) async =>
        tester.semantics.tap(find.semantics.byPredicate((node) => node.label.startsWith('Negar'))),
  };

  for (final MapEntry(key: way, value: press) in ways.entries) {
    group('what cannot be taken back, by $way', () {
      testWidgets('only asks at the first press, in its own place, and says so aloud', (tester) async {
        await show(tester);
        final place = tester.getRect(button);
        await press(tester);
        await tester.pump();
        expect(done, 0);
        expect(asks(tester), isTrue);
        expect(tester.getRect(button), place);
        expect(find.bySemanticsLabel('Confirma mais uma vez. O bot segue sem isso.'), findsOneWidget);
      });

      testWidgets('is done at the second, a moment later, once', (tester) async {
        await show(tester);
        await press(tester);
        await later(tester);
        await press(tester);
        await tester.pump();
        expect(done, 1);
        expect(asks(tester), isFalse);
        await later(tester);
        await press(tester);
        expect(done, 1);
        await tester.pumpAndSettle();
      });

      testWidgets('is not done by presses one right after another, however many', (tester) async {
        await show(tester);
        for (var i = 0; i < 6; i++) {
          await press(tester);
          await tester.pump();
          await tester.pump(answerGuard ~/ 3);
        }
        expect(done, 0);
        expect(asks(tester), isTrue);
        await later(tester);
        await press(tester);
        expect(done, 1);
      });
    });
  }

  testWidgets('a nervous double tap is one press', (tester) async {
    await show(tester);
    await tester.tap(button);
    await tester.pump(const Duration(milliseconds: 60));
    await tester.tap(button);
    await tester.pump();
    expect(done, 0);
  });

  testWidgets('is not done once the control moved, whether or not a frame was drawn since', (tester) async {
    await show(tester);
    await tester.tap(button);
    await later(tester);
    change(() => low = 40);
    await tester.pump();
    await tester.pump();
    expect(asks(tester), isFalse);
    expect(find.bySemanticsLabel(t.confirm.withdrawn), findsOneWidget);
    await tester.tap(button);
    await tester.pump();
    expect(done, 0, reason: 'that was a first press, at the new place');
    await later(tester);
    await tester.tap(button);
    expect(done, 1);
  });

  testWidgets('is not done once it is about something else, and does not come back with the first', (tester) async {
    await show(tester);
    await tester.tap(button);
    await later(tester);
    change(() => of = 'another request');
    await tester.pump();
    expect(asks(tester), isFalse);
    change(() => of = 'a request');
    await tester.pump();
    expect(asks(tester), isFalse);
    await tester.tap(button);
    expect(done, 0);
  });

  testWidgets('is not done by another control that came in its place', (tester) async {
    await show(tester);
    await tester.tap(button);
    await later(tester);
    change(() => key = const ValueKey(2));
    await tester.pump();
    await tester.tap(button);
    expect(done, 0);
  });

  testWidgets('with nothing to lose, one press does it', (tester) async {
    await show(tester);
    loses = false;
    await tester.tap(button);
    expect(done, 1);
  });

  group('a press that is not a new one', () {
    testWidgets('a held Enter never confirms', (tester) async {
      await show(tester);
      focusIn(tester, button);
      await tester.pump();
      await tester.sendKeyDownEvent(LogicalKeyboardKey.enter);
      for (var i = 0; i < 3; i++) {
        await later(tester);
        await tester.sendKeyRepeatEvent(LogicalKeyboardKey.enter);
      }
      expect(done, 0);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.enter);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      expect(done, 1);
    });

    testWidgets('a finger that went down too soon and came up later does not confirm', (tester) async {
      await show(tester);
      await tester.tap(button);
      await tester.pump();
      final finger = await tester.startGesture(tester.getCenter(button));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      await finger.up();
      await tester.pump();
      expect(done, 0);
    });

    testWidgets('nor one that waited on the button until the question was old enough', (tester) async {
      await show(tester);
      await tester.tap(button);
      await tester.pump();
      await tester.pump(answerGuard - const Duration(milliseconds: 100));
      final finger = await tester.startGesture(tester.getCenter(button));
      await tester.pump(const Duration(milliseconds: 200));
      await finger.up();
      expect(done, 0);
    });
  });

  group('in an app that is late', () {
    /// It asks, and has been ready for a while. Gives when that was on screen, on the clock of the engine.
    Future<Duration> asked(WidgetTester tester) async {
      await show(tester);
      await tester.tap(button);
      await tester.pump();
      await tester.pump();
      final shown = SchedulerBinding.instance.currentSystemFrameTimeStamp;
      await tester.pump(answerGuard * 3);
      return shown;
    }

    Future<void> tapMadeAt(WidgetTester tester, Duration at) async {
      final finger = await tester.createGesture();
      await finger.down(tester.getCenter(button), timeStamp: at);
      await finger.up(timeStamp: at + const Duration(milliseconds: 40));
    }

    testWidgets('a tap made too soon does not confirm, though heard later', (tester) async {
      await tapMadeAt(tester, await asked(tester) + answerGuard ~/ 2);
      expect(done, 0);
    });

    testWidgets('nor does it when a second finger came down before it was let go', (tester) async {
      final shown = await asked(tester);
      final first = await tester.createGesture(pointer: 7);
      final second = await tester.createGesture(pointer: 8);
      await first.down(tester.getCenter(button), timeStamp: shown + answerGuard ~/ 2);
      await second.down(tester.getCenter(button), timeStamp: shown + answerGuard * 2);
      await first.up(timeStamp: shown + answerGuard * 2);
      expect(done, 0);
      await second.up();
    });

    testWidgets('one made in time does', (tester) async {
      await tapMadeAt(tester, await asked(tester) + answerGuard);
      expect(done, 1);
    });

    testWidgets('the time counts from when the question was on screen, and not from the press', (tester) async {
      await show(tester);
      await tester.tap(button);
      // The app is too busy to draw.
      await tester.binding.delayed(answerGuard * 3);
      await tester.pump();
      await tester.pump(answerGuard ~/ 2);
      await tester.tap(button);
      expect(done, 0);
    });
  });

  group('the question goes away', () {
    testWidgets('by itself after a few seconds, and a press is again a first one', (tester) async {
      await show(tester);
      await tester.tap(button);
      await later(tester);
      expect(asks(tester), isTrue);
      await tester.pump(Asking.asks - answerGuard);
      expect(asks(tester), isFalse);
      expect(find.bySemanticsLabel(t.confirm.withdrawn), findsOneWidget);
      await tester.pump(Asking.tells);
      expect(find.bySemanticsLabel(t.confirm.withdrawn), findsNothing);
      await tester.tap(button);
      expect(done, 0);
    });

    for (final shift in [false, true]) {
      testWidgets('when the owner goes on with ${shift ? 'Shift and ' : ''}Tab', (tester) async {
        await show(tester);
        await tester.tap(button);
        await later(tester);
        if (shift) await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
        await tester.sendKeyEvent(LogicalKeyboardKey.tab);
        if (shift) await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
        await tester.pump();
        expect(asks(tester), isFalse);
        focusIn(tester, button);
        await tester.pump();
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        expect(done, 0);
      });
    }

    testWidgets('when they press something else', (tester) async {
      await show(tester);
      await tester.tap(button);
      await later(tester);
      await tester.tap(find.text('Outro'));
      await tester.pump();
      expect(asks(tester), isFalse);
    });

    testWidgets('when they write, and the field kept the focus', (tester) async {
      await show(tester);
      field.requestFocus();
      await tester.pump();
      await tester.tap(button, kind: PointerDeviceKind.mouse);
      await tester.pump();
      expect(asks(tester), isTrue);
      expect(field.hasFocus, isTrue);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyA);
      await tester.pump();
      expect(asks(tester), isFalse);
    });

    testWidgets('with Escape, which does nothing else', (tester) async {
      await show(tester);
      await tester.tap(button);
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pump();
      expect(asks(tester), isFalse);
      expect(outer, isEmpty);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      expect(outer, [LogicalKeyboardKey.escape]);
    });

    testWidgets('and not because the focus went elsewhere by itself', (tester) async {
      await show(tester);
      await tester.tap(button);
      await later(tester);
      FocusManager.instance.primaryFocus?.unfocus();
      await tester.pump();
      expect(asks(tester), isTrue);
      await tester.tap(button);
      expect(done, 1);
    });
  });

  testWidgets('a control that goes while it asks leaves nothing behind', (tester) async {
    await show(tester);
    await tester.tap(button);
    await tester.pump();
    await tester.pumpWidget(const SizedBox());
    // The binding fails a test that ends with a timer.
  });

  testWidgets('fills the width that its place gives it, and takes no more than its words where it may choose', (
    tester,
  ) async {
    const confirm = Confirm(of: 'a request', says: 'Negar', does: 'O bot segue sem isso.', onConfirm: _nothing);
    double drawn() => tester.getSize(find.byType(AnswerFace)).width;
    await showWidget(tester, const SizedBox(width: 300, child: confirm));
    expect(drawn(), 300);
    await showWidget(tester, const Align(child: confirm));
    expect(drawn(), lessThan(200));
  });

  testWidgets('a screen reader hears only the text that is seen', (tester) async {
    final handle = tester.ensureSemantics();
    await show(tester);
    String label() => tester.getSemantics(find.bySemanticsLabel(RegExp('^Negar'))).label;
    expect(label(), 'Negar');
    await tester.tap(button);
    await tester.pump();
    expect(label(), 'Negar?');
    handle.dispose();
  });
}

void _nothing() {}
