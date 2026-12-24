import 'dart:ui' show CheckedState, Tristate;

import 'package:app/ui/press.dart';
import 'package:flutter/foundation.dart';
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

  testWidgets('goes from the screen under a finger, and tells nothing of it', (tester) async {
    final grounds = <bool>[];
    await showWidget(tester, _Heard(grounds));
    final finger = await tester.startGesture(tester.getCenter(find.byType(Press)));
    await tester.pump(const Duration(milliseconds: 200));
    expect(grounds, [true]);
    tester.state<_HeardState>(find.byType(_Heard)).leave();
    await tester.pump();
    expect(tester.takeException(), isNull);
    expect(grounds, [true]);
    await finger.up();
  });

  testWidgets('a box says whether it is checked, and Space checks it and Enter does not', (tester) async {
    final semantics = tester.ensureSemantics();
    final toggled = <bool>[];
    final began = <Duration>[];
    final focus = FocusNode();
    addTearDown(focus.dispose);
    Widget box({bool dim = false}) => CheckPress(
      checked: true,
      dim: dim,
      onToggle: toggled.add,
      onBegan: began.add,
      focusNode: focus,
      child: const SizedBox(width: 100, height: 44, child: Text('Nina')),
    );
    await showWidget(tester, box());
    final said = tester.getSemantics(find.text('Nina')).getSemanticsData();
    expect(said.flagsCollection.isChecked, CheckedState.isTrue);
    expect(said.flagsCollection.isInMutuallyExclusiveGroup, isFalse);
    expect(said.flagsCollection.isButton, isFalse);
    focus.requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    expect(toggled, isEmpty);
    await tester.sendKeyEvent(LogicalKeyboardKey.space);
    await tester.tap(find.text('Nina'));
    expect(toggled, [false, false]);
    expect(began, hasLength(2));
    await showWidget(tester, box(dim: true));
    await tester.tap(find.text('Nina'));
    expect(toggled, hasLength(2));
    semantics.dispose();
  });

  testWidgets('VoiceOver knows the chosen radio by its being selected, and TalkBack is not told twice', (tester) async {
    final semantics = tester.ensureSemantics();
    await showWidget(tester, choice('menta', (_) {}));
    Tristate selected(String name) => tester.getSemantics(find.text(name)).flagsCollection.isSelected;
    expect(
      (selected('menta'), selected('céu')),
      defaultTargetPlatform == TargetPlatform.iOS
          ? (Tristate.isTrue, Tristate.isFalse)
          : (Tristate.none, Tristate.none),
    );
    semantics.dispose();
  }, variant: const TargetPlatformVariant({TargetPlatform.iOS, TargetPlatform.android}));

  testWidgets('a radio says when a press of it began, and takes the focus node of its page', (tester) async {
    final began = <Duration>[];
    final focus = FocusNode();
    addTearDown(focus.dispose);
    await showWidget(
      tester,
      Radios<int>(
        label: 'Cor',
        value: null,
        onPick: (_) {},
        child: RadioPress<int>(
          value: 1,
          onBegan: began.add,
          focusNode: focus,
          builder: (context, {required chosen}) => const SizedBox(width: 100, height: 44, child: Text('menta')),
        ),
      ),
    );
    focus.requestFocus();
    await tester.pump();
    expect(focus.hasPrimaryFocus, isTrue);
    await tester.tap(find.text('menta'));
    expect(began, hasLength(1));
    await tester.pumpWidget(const SizedBox());
  });
}

/// What has a [Press], and shows whether the pointer is on it, as a row does.
class _Heard extends StatefulWidget {
  const _Heard(this.grounds);
  final List<bool> grounds;

  @override
  State<_Heard> createState() => _HeardState();
}

class _HeardState extends State<_Heard> {
  bool _there = true;
  void leave() => setState(() => _there = false);

  @override
  Widget build(BuildContext context) => _there
      ? Press(
          onPress: () {},
          onHold: () {},
          onGround: (over) => setState(() => widget.grounds.add(over)),
          child: const SizedBox(width: 100, height: 44),
        )
      : const SizedBox.shrink();
}
