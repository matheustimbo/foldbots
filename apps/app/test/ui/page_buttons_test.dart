import 'dart:ui' show Tristate;

import 'package:app/theme/theme.dart';
import 'package:app/ui/card.dart';
import 'package:app/ui/page_buttons.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../app_kit.dart';

void main() {
  setUpAll(loadFonts);

  testWidgets('a main button is pressed with a finger and with Enter, also while something is missing', (tester) async {
    var done = 0;
    await showWidget(tester, MainButton('Criar', faint: true, onPress: () => done++));
    await tester.tap(find.text('Criar'));
    focusIn(tester, find.byType(MainButton));
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    expect(done, 2);
  });

  testWidgets('one that is at work shows it, says that it is off, and keeps the focus', (tester) async {
    final semantics = tester.ensureSemantics();
    var done = 0;
    await showWidget(tester, MainButton('Criando', busy: true, onPress: () => done++));
    expect(find.byType(Dots), findsOneWidget);
    await tester.tap(find.text('Criando'), warnIfMissed: false);
    expect(done, 0);
    final said = tester.getSemantics(find.text('Criando')).getSemanticsData();
    expect(said.flagsCollection.isEnabled, Tristate.isFalse);
    expect(said.flagsCollection.isButton, isTrue);
    focusIn(tester, find.byType(MainButton));
    await tester.pump();
    expect(Focus.of(tester.element(find.text('Criando'))).hasFocus, isTrue);
    await tester.pumpWidget(const SizedBox());
    semantics.dispose();
  });

  testWidgets('one that does not fade keeps its colour while it is at work', (tester) async {
    Future<Color?> letters({required bool busy, bool fades = true}) async {
      await showWidget(tester, MainButton('Criar', busy: busy, fades: fades, onPress: () {}));
      final color = DefaultTextStyle.of(tester.element(find.text('Criar'))).style
          .merge(tester.widget<Text>(find.text('Criar')).style)
          .color;
      await tester.pumpWidget(const SizedBox());
      return color;
    }

    final strong = await letters(busy: false);
    expect(await letters(busy: true, fades: false), strong);
    expect(await letters(busy: true), isNot(strong));
  });

  testWidgets('both have room for a finger, and their letters, twice as large, fit', (tester) async {
    await showWidget(
      tester,
      Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          MainButton('Salvar o que mudou neste bot agora', onPress: () {}),
          QuietButton('Descartar o que mudou', onPress: () {}),
        ],
      ),
      textScale: 2,
    );
    expect(tester.takeException(), isNull);
    expect(tester.getSize(find.byType(QuietButton)).height, greaterThanOrEqualTo(Sizes.touch));
    expect(tester.getSize(find.byType(MainButton)).height, greaterThanOrEqualTo(50));
  });
}
