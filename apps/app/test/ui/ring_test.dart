import 'package:app/ui/press.dart';
import 'package:app/ui/ring.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../app_kit.dart';

void main() {
  final (first, second) = (FocusNode(debugLabel: 'one'), FocusNode(debugLabel: 'two'));
  tearDownAll(() {
    first.dispose();
    second.dispose();
  });

  Future<void> show(WidgetTester tester) => showWidget(
    tester,
    RingScope(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Press(
            focusNode: first,
            onPress: () {},
            child: const SizedBox(width: 100, height: 50, child: Text('one')),
          ),
          Press(
            focusNode: second,
            onPress: () {},
            child: const SizedBox(width: 100, height: 50, child: Text('two')),
          ),
        ],
      ),
    ),
  );

  bool hasRing(WidgetTester tester, String text) => tester
      .widgetList<DecoratedBox>(find.ancestor(of: find.text(text), matching: find.byType(DecoratedBox)))
      .any((box) => (box.decoration as BoxDecoration).border != null);

  testWidgets('the focus shows for who goes by the keyboard, and not for who pressed with a mouse', (tester) async {
    await show(tester);
    await tester.tap(find.text('one'), kind: PointerDeviceKind.mouse);
    await tester.pump();
    expect(first.hasPrimaryFocus, isTrue);
    expect(hasRing(tester, 'one'), isFalse);

    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pump();
    expect(second.hasPrimaryFocus, isTrue);
    expect(hasRing(tester, 'two'), isTrue);

    await tester.tap(find.text('one'), kind: PointerDeviceKind.mouse);
    await tester.pump();
    expect((hasRing(tester, 'one'), hasRing(tester, 'two')), (false, false));

    // What was pressed is pressed again by a key: now they go by the keyboard.
    await tester.sendKeyEvent(LogicalKeyboardKey.space);
    await tester.pump();
    expect(hasRing(tester, 'one'), isTrue);
  });

  testWidgets('what the app gives the focus to shows it only after a key', (tester) async {
    await show(tester);
    first.requestFocus();
    await tester.pump();
    expect(hasRing(tester, 'one'), isFalse, reason: 'no key was used yet');
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    first.requestFocus();
    await tester.pump();
    expect(hasRing(tester, 'one'), isTrue);
  });

  testWidgets('a shortcut is not going by the keyboard', (tester) async {
    await show(tester);
    await tester.tap(find.text('one'), kind: PointerDeviceKind.mouse);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyC);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    second.requestFocus();
    await tester.pump();
    expect(hasRing(tester, 'two'), isFalse);
  });
}
