import 'dart:ui' show CheckedState, Tristate;

import 'package:app/ui/picks.dart';
import 'package:app/ui/press.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../app_kit.dart';

void main() {
  setUpAll(loadFonts);

  const picks = [
    Pick(value: 1, name: 'Mais forte', says: 'Pensa mais'),
    Pick(value: 2, name: 'Mais rápido', says: 'Responde antes', locked: 'Ainda não dá'),
    Pick(value: 3, name: 'Outro', says: 'Outra coisa'),
  ];

  testWidgets('a choice says each name, what it means, and why one cannot be chosen', (tester) async {
    final semantics = tester.ensureSemantics();
    await showWidget(tester, Picks<int>(label: 'Força', value: 1, picks: picks, onPick: (_) {}));
    final chosen = tester.getSemantics(find.text('Mais forte')).getSemanticsData();
    expect(chosen.label, 'Mais forte\nPensa mais');
    expect(chosen.flagsCollection.isChecked, CheckedState.isTrue);
    final locked = tester.getSemantics(find.text('Mais rápido')).getSemanticsData();
    expect(locked.label, 'Mais rápido\nResponde antes\nAinda não dá');
    expect(locked.flagsCollection.isEnabled, Tristate.isFalse);
    expect(locked.hasAction(SemanticsAction.tap), isFalse);
    semantics.dispose();
  });

  testWidgets('one that is locked is not chosen by a finger, and the arrows pass over it', (tester) async {
    final picked = <int>[];
    await showWidget(tester, Picks<int>(label: 'Força', value: 1, picks: picks, onPick: picked.add));
    await tester.tap(find.text('Mais rápido'));
    expect(picked, isEmpty);
    focusIn(tester, find.byType(Press).first);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    expect(picked, [3]);
  });

  testWidgets('its letters, twice as large, fit a phone', (tester) async {
    await showWidget(tester, Picks<int>(label: 'Força', value: 1, picks: picks, onPick: (_) {}), textScale: 2);
    expect(tester.takeException(), isNull);
  });
}
