import 'dart:ui' show CheckedState, Tristate;

import 'package:app/ui/press.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../app_kit.dart';

void main() {
  Widget choice(String? value, ValueChanged<String> onPick) => Radios<String>(
    label: 'Cor',
    value: value,
    onPick: onPick,
    child: Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        for (final each in ['menta', 'pêssego', 'céu'])
          RadioPress<String>(
            value: each,
            builder: (context, {required chosen}) => SizedBox(width: 200, height: 44, child: Text(each)),
          ),
      ],
    ),
  );

  testWidgets('a radio says that it is one, of which choice, and whether it is chosen', (tester) async {
    final semantics = tester.ensureSemantics();
    await showWidget(tester, choice('menta', (_) {}));
    final chosen = tester.getSemantics(find.text('menta')).getSemanticsData();
    expect(chosen.flagsCollection.isInMutuallyExclusiveGroup, isTrue);
    expect(chosen.flagsCollection.isChecked, CheckedState.isTrue);
    expect(chosen.flagsCollection.isButton, isFalse);
    final other = tester.getSemantics(find.text('céu')).getSemanticsData();
    expect(other.flagsCollection.isChecked, CheckedState.isFalse);
    final group = find.semantics.byPredicate((node) => node.role == SemanticsRole.radioGroup).evaluate().single;
    expect(group.label, 'Cor');
    semantics.dispose();
  });

  testWidgets('the arrows choose, from the one that is chosen, and the one chosen chooses nothing', (tester) async {
    final picked = <String>[];
    await showWidget(tester, choice('menta', picked.add));
    focusIn(tester, find.byType(Press).first);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.space);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    expect(picked, isEmpty);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    expect(picked, ['pêssego']);
    await tester.tap(find.text('céu'));
    expect(picked, ['pêssego', 'céu']);
    await tester.tap(find.text('menta'));
    expect(picked, ['pêssego', 'céu']);
  });

  testWidgets('a tab says that it is one, and which is shown', (tester) async {
    final semantics = tester.ensureSemantics();
    await showWidget(
      tester,
      Semantics(
        container: true,
        role: SemanticsRole.tabBar,
        explicitChildNodes: true,
        child: Row(
          children: [
            Press(kind: PressKind.tab, selected: true, onPress: () {}, child: const Text('Forma')),
            Press(kind: PressKind.tab, selected: false, onPress: () {}, child: const Text('Olhos')),
          ],
        ),
      ),
    );
    final shown = tester.getSemantics(find.text('Forma')).getSemanticsData();
    expect(shown.role, SemanticsRole.tab);
    expect(shown.flagsCollection.isSelected, Tristate.isTrue);
    expect(shown.flagsCollection.isButton, isFalse);
    expect(tester.getSemantics(find.text('Olhos')).getSemanticsData().flagsCollection.isSelected, Tristate.isFalse);
    semantics.dispose();
  });
}
