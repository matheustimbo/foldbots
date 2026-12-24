import 'package:app/ui/asking.dart';
import 'package:app/ui/press.dart';
import 'package:app/ui/still.dart';
import 'package:app/words/words.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../app_kit.dart';

void main() {
  late int done;
  late double low;
  late String about;
  late StateSetter change;

  group('one press that cannot be taken back', () {
    final button = find.byType(StillPress);

    Future<void> show(WidgetTester tester) async {
      (done, low, about) = (0, 0, 'one device');
      await showWidget(
        tester,
        StatefulBuilder(
          builder: (context, setState) {
            change = setState;
            return Column(
              children: [
                SizedBox(height: 50 + low),
                StillPress(about: about, onPress: () => done++, child: const Text('Fui eu')),
              ],
            );
          },
        ),
      );
    }

    Future<void> settle(WidgetTester tester) async {
      await tester.pump();
      await tester.pump(answerGuard);
    }

    double opacity(WidgetTester tester) =>
        tester.widget<Opacity>(find.descendant(of: button, matching: find.byType(Opacity))).opacity;

    testWidgets('counts once the button was on screen for a while', (tester) async {
      await show(tester);
      await settle(tester);
      await tester.tap(button);
      expect(done, 1);
    });

    testWidgets('before that it does nothing, is faint until one counts, and the page says why', (tester) async {
      await show(tester);
      await tester.tap(button);
      await tester.pump();
      expect(done, 0);
      expect(opacity(tester), lessThan(1));
      expect(find.text(t.early), findsOneWidget);
      await settle(tester);
      expect(opacity(tester), 1);
      await tester.tap(button);
      expect(done, 1);
      await tester.pump(const Duration(seconds: 3));
      expect(find.text(t.early), findsNothing);
    });

    testWidgets('a press that carries no time of its own waits for all of it too', (tester) async {
      final semantics = tester.ensureSemantics();
      await show(tester);
      await tester.pump();
      await tester.pump(answerGuard - const Duration(milliseconds: 1));
      tester.semantics.tap(find.semantics.byLabel('Fui eu'));
      expect(done, 0);
      await tester.pump(const Duration(milliseconds: 1));
      tester.semantics.tap(find.semantics.byLabel('Fui eu'));
      expect(done, 1);
      await tester.pump(const Duration(seconds: 3));
      semantics.dispose();
    });

    testWidgets('what moves the button starts the time again', (tester) async {
      await show(tester);
      await settle(tester);
      change(() => low = 30);
      await tester.pump();
      await tester.tap(button);
      expect(done, 0);
      await settle(tester);
      await tester.tap(button);
      expect(done, 1);
      await tester.pump(const Duration(seconds: 3));
    });

    testWidgets('and so does what makes it about something else', (tester) async {
      await show(tester);
      await settle(tester);
      change(() => about = 'another device');
      await tester.pump();
      await tester.tap(button);
      expect(done, 0);
      await tester.pump(const Duration(seconds: 3));
    });

    testWidgets('a finger that was down before the change does nothing', (tester) async {
      await show(tester);
      await settle(tester);
      final finger = await tester.startGesture(tester.getCenter(button));
      change(() => about = 'another device');
      await settle(tester);
      await finger.up();
      expect(done, 0);
      await tester.pump(const Duration(seconds: 3));
    });
  });

  group('a question that stays', () {
    late Asking asking;
    final button = find.byType(AskPress);

    Future<void> show(WidgetTester tester) async {
      (done, low, about) = (0, 0, 'a bot');
      asking = Asking.standing();
      addTearDown(asking.dispose);
      await showWidget(
        tester,
        ListenableBuilder(
          listenable: asking,
          builder: (context, _) => StatefulBuilder(
            builder: (context, setState) {
              change = setState;
              asking.about(about);
              return Column(
                children: [
                  SizedBox(height: 50 + low),
                  AskPress(
                    asking: asking,
                    onConfirm: () => done++,
                    child: Text(asking.isAsking ? 'Remover mesmo' : 'Remover'),
                  ),
                  if (asking.isAsking) Press(onPress: asking.cancel, child: const Text('Cancelar')),
                ],
              );
            },
          ),
        ),
      );
    }

    Future<void> armed(WidgetTester tester) async {
      await tester.pump();
      await tester.pump();
      await tester.pump(Asking.armed);
    }

    testWidgets('is answered by a second press, as long as it takes the owner to read', (tester) async {
      await show(tester);
      await tester.tap(button);
      await armed(tester);
      await tester.pump(const Duration(minutes: 2));
      expect(asking.isAsking, isTrue);
      await tester.tap(button);
      expect(done, 1);
      expect(asking.isAsking, isFalse);
    });

    testWidgets('a nervous double tap is one press, and the page says so', (tester) async {
      await show(tester);
      await tester.tap(button);
      await tester.pump(const Duration(milliseconds: 60));
      await tester.tap(button);
      await tester.pump();
      expect(done, 0);
      expect(asking.isAsking, isTrue);
      expect(find.text(t.early), findsOneWidget);
      await tester.pump(const Duration(seconds: 3));
    });

    testWidgets('is withdrawn when the button moves, or when what it is about changes', (tester) async {
      await show(tester);
      for (final move in [() => low = 40.0, () => about = 'the same bot, at work']) {
        await tester.tap(button);
        await armed(tester);
        change(move);
        await tester.pump();
        await tester.pump();
        expect(asking.isAsking, isFalse);
        expect(asking.wasWithdrawn, isTrue);
      }
      expect(done, 0);
    });

    testWidgets('stays when its way out has to scroll into view, on a phone', (tester) async {
      (done, about) = (0, 'a bot');
      asking = Asking.standing();
      addTearDown(asking.dispose);
      final acts = GlobalKey();
      await showWidget(
        tester,
        ListenableBuilder(
          listenable: asking,
          builder: (context, _) {
            asking.about(about);
            // A sliver is moved by the layout of the next frame.
            return CustomScrollView(
              slivers: [
                SliverToBoxAdapter(
                  child: Column(
                    children: [
                      const SizedBox(height: 790),
                      Column(
                        key: acts,
                        children: [
                          AskPress(
                            asking: asking,
                            onConfirm: () => done++,
                            onAsk: () => WidgetsBinding.instance.addPostFrameCallback(
                              (_) => acts.currentContext!.findRenderObject()!.showOnScreen(),
                            ),
                            child: const SizedBox(height: 44, child: Text('Remover')),
                          ),
                          if (asking.isAsking)
                            Press(
                              onPress: asking.cancel,
                              child: const SizedBox(height: 44, child: Text('Cancelar')),
                            ),
                        ],
                      ),
                    ],
                  ),
                ),
              ],
            );
          },
        ),
      );
      final before = tester.getTopLeft(button);
      await tester.tap(button);
      await armed(tester);
      expect(tester.getTopLeft(button).dy, lessThan(before.dy));
      expect(asking.isAsking, isTrue);
      // It was where it is now for less than it has to be.
      await tester.tap(button);
      await tester.pump(Asking.armed);
      expect(done, 0);
      await tester.tap(button);
      expect(done, 1);
      await tester.pump(const Duration(seconds: 3));
    });

    testWidgets('goes with Escape, or with its way out, which gives the focus back', (tester) async {
      await show(tester);
      await tester.tap(button);
      await armed(tester);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pump();
      expect((asking.isAsking, asking.wasWithdrawn), (false, false));
      await tester.tap(button);
      await armed(tester);
      await tester.tap(find.text('Cancelar'));
      await tester.pump();
      expect(asking.isAsking, isFalse);
      expect(FocusManager.instance.primaryFocus?.context?.findAncestorWidgetOfExactType<AskPress>(), isNotNull);
      expect(done, 0);
    });
  });
}
