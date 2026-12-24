import 'package:app/screens/talk/lock.dart';
import 'package:app/ui/press.dart';
import 'package:app/ui/still.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../../app_kit.dart';

void main() {
  late LetterLock lock;
  late int done;
  late int refused;
  final button = find.byType(LetterPress);

  Future<void> show(WidgetTester tester) async {
    (done, refused) = (0, 0);
    lock = LetterLock(onRefused: () => refused++);
    addTearDown(lock.dispose);
    await showWidget(
      tester,
      LockGate(
        lock: lock,
        child: LetterPress(lock: lock, onPress: () => done++, child: const SizedBox.square(dimension: 60)),
      ),
    );
  }

  void moves(double to) => lock.look({'a': Rect.fromLTWH(0, to, 100, 50)});
  Future<void> second(WidgetTester tester) async {
    await tester.pump();
    await tester.pump();
    await tester.pump(answerGuard);
    await tester.pump();
  }

  testWidgets('a conversation with no letter keeps no press away', (tester) async {
    await show(tester);
    lock.look(const {});
    await tester.tap(button);
    expect((done, refused), (1, 0));
  });

  testWidgets('a press does nothing for a second after a letter arrives, by a pointer or a key, and then works', (
    tester,
  ) async {
    await show(tester);
    moves(0);
    await tester.pump();
    await tester.tap(button, warnIfMissed: false); // the lock is over it
    focusIn(tester, button);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    expect((done, refused), (0, 2));
    await second(tester);
    await tester.tap(button);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    expect((done, refused), (2, 2));
  });

  testWidgets('what goes down inside the second is refused, though it comes up after', (tester) async {
    await show(tester);
    moves(0);
    await tester.pump();
    final finger = await tester.startGesture(tester.getCenter(button));
    await second(tester);
    await finger.up();
    expect((done, refused), (0, 1));
  });

  testWidgets('what goes down before a letter moves and comes up after is refused', (tester) async {
    await show(tester);
    moves(0);
    await second(tester);
    final finger = await tester.startGesture(tester.getCenter(button));
    moves(20);
    await tester.pump();
    await finger.up();
    expect((done, refused), (0, 1));
  });

  testWidgets('a press made inside the second is refused, though the app hears of it after', (tester) async {
    await show(tester);
    moves(0);
    await tester.pump();
    await tester.pump();
    final shown = tester.binding.currentSystemFrameTimeStamp;
    await tester.pump(answerGuard);
    await tester.pump();
    expect(lock.isLocked, isFalse);
    Future<void> press(Duration at) async {
      final finger = TestPointer();
      await tester.sendEventToBinding(finger.down(tester.getCenter(button), timeStamp: at));
      await tester.sendEventToBinding(finger.up(timeStamp: at));
    }

    await press(shown + answerGuard ~/ 2);
    expect((done, refused), (0, 1));
    await press(shown + answerGuard * 1.2);
    expect((done, refused), (1, 1));
  });

  testWidgets('less than a pixel is no move, and a letter that leaves is one', (tester) async {
    await show(tester);
    moves(0);
    await second(tester);
    moves(0.6);
    expect(lock.isLocked, isFalse);
    lock.look(const {});
    expect(lock.isLocked, isTrue);
  });

  testWidgets('keeps a control of its own rules still too, by a pointer or a key', (tester) async {
    (done, refused) = (0, 0);
    lock = LetterLock(onRefused: () => refused++);
    addTearDown(lock.dispose);
    final press = find.byType(Press);
    await showWidget(
      tester,
      LockGate(
        lock: lock,
        child: Press(onPress: () => done++, child: const SizedBox.square(dimension: 60)),
      ),
    );
    moves(0);
    await tester.pump();
    await tester.tap(press, warnIfMissed: false); // the lock is over it
    focusIn(tester, press);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    expect((done, refused), (0, 2));
    await second(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    expect(done, 1);
  });

  testWidgets('a space in a field is a space, whatever moves', (tester) async {
    lock = LetterLock(onRefused: () => refused++);
    addTearDown(lock.dispose);
    refused = 0;
    final focus = FocusNode();
    addTearDown(focus.dispose);
    await showWidget(tester, LockGate(lock: lock, child: TextFieldForTest(focus)));
    focus.requestFocus();
    await tester.pump();
    moves(0);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.space);
    expect(refused, 0);
    await second(tester);
  });

  testWidgets('says to the client when the press was made', (tester) async {
    await show(tester);
    var clock = 5000;
    lock.clock = () => clock;
    moves(0);
    final frame = tester.binding.currentSystemFrameTimeStamp;
    clock = 9000;
    lock.began(frame + const Duration(milliseconds: 1500));
    expect(lock.pressedAt, 6500);
    lock.began(Duration.zero);
    expect(lock.pressedAt, isNull);
    await second(tester);
  });
}
