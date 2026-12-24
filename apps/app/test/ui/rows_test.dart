import 'dart:ui' show Tristate;

import 'package:app/theme/theme.dart';
import 'package:app/ui/fold.dart';
import 'package:app/ui/icon.dart';
import 'package:app/ui/press.dart';
import 'package:app/ui/rows.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../app_kit.dart';

/// A page with one row that opens on [inside].
class _Page extends StatefulWidget {
  const _Page({this.inside = const Text('dentro'), this.above = 0});
  final Widget inside;
  final double above;

  @override
  State<_Page> createState() => _PageState();
}

class _PageState extends State<_Page> {
  bool open = false;

  @override
  Widget build(BuildContext context) => SingleChildScrollView(
    child: Column(
      children: [
        SizedBox(height: widget.above),
        SheetRows(
          children: [
            const PlateRow(icon: Pic.phone, name: 'Aparelhos', says: Text('3 aparelhos')),
            Fold(
              icon: Pic.acts,
              name: 'Como age',
              says: const Text('Age direto'),
              open: open,
              onToggle: () => setState(() => open = !open),
              child: widget.inside,
            ),
          ],
        ),
        const SizedBox(height: 400),
      ],
    ),
  );
}

void main() {
  setUpAll(loadFonts);

  /// The lines between the rows that are painted now.
  int lines(WidgetTester tester) {
    final color = tester.element(find.byType(SheetRows)).fold.color.divider;
    var count = 0;
    for (final paint in find.descendant(of: find.byType(SheetRows), matching: find.byType(CustomPaint)).evaluate()) {
      final render = paint.renderObject!;
      try {
        expect(render, paints..rect(color: color));
        count++;
      } on TestFailure {
        continue;
      }
    }
    return count;
  }

  Widget three({bool? open}) => SheetRows(
    children: [
      for (final (i, name) in ['um', 'dois', 'três'].indexed)
        PlateRow(icon: Pic.phone, name: name, selected: i == 1 ? open : null, onPress: () {}),
    ],
  );

  testWidgets('a line stands between two rows, and not beside the one that is open', (tester) async {
    await showWidget(tester, three());
    expect(lines(tester), 2);
    await showWidget(tester, three(open: true));
    await tester.pump();
    expect(lines(tester), 0);
  });

  testWidgets('the pointer takes the line away, and builds only the row under it', (tester) async {
    await showWidget(tester, three());
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: Offset.zero);
    addTearDown(mouse.removePointer);
    await mouse.moveTo(tester.getCenter(find.text('um')));
    final rebuilt = await rebuiltBy(tester, () {});
    expect(rebuilt.where((element) => element.widget is SheetRows || element.widget is SheetRow), isEmpty);
    expect(lines(tester), 1);
    await mouse.moveTo(Offset.zero);
    await tester.pump();
    expect(lines(tester), 2);
  });

  testWidgets('a row that opens says whether it is open, and has what it opened under it', (tester) async {
    final semantics = tester.ensureSemantics();
    await showWidget(tester, const _Page());
    final row = find.ancestor(of: find.text('Como age'), matching: find.byType(Press));
    SemanticsData said() => tester.getSemantics(row).getSemanticsData();
    expect(said().label, 'Como age\nAge direto');
    expect(said().flagsCollection.isExpanded, Tristate.isFalse);
    expect(find.text('dentro'), findsNothing);
    focusIn(tester, row);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(said().flagsCollection.isExpanded, Tristate.isTrue);
    expect(find.text('dentro'), findsOneWidget);
    semantics.dispose();
  });

  testWidgets('what a row opens comes into view', (tester) async {
    await showWidget(tester, const _Page(inside: SizedBox(height: 200), above: 650));
    await tester.tap(find.text('Como age'));
    await tester.pumpAndSettle();
    expect(tester.getRect(find.byType(Fold)).bottom, lessThanOrEqualTo(phone.height - 12));
  });

  testWidgets('the focus comes to the row when what had it in there goes away, and not when it only moves', (
    tester,
  ) async {
    final there = ValueNotifier(true);
    addTearDown(there.dispose);
    await showWidget(
      tester,
      _Page(
        inside: ValueListenableBuilder(
          valueListenable: there,
          builder: (context, there, _) => Column(
            children: [
              if (there) Press(key: const ValueKey('um'), onPress: () {}, child: const Text('um')),
              Press(key: const ValueKey('dois'), onPress: () {}, child: const Text('dois')),
            ],
          ),
        ),
      ),
    );
    await tester.tap(find.text('Como age'));
    await tester.pumpAndSettle();
    FocusNode focusOf(String text) => Focus.of(tester.element(find.text(text)));
    focusOf('dois').requestFocus();
    await tester.pump();
    focusOf('um').requestFocus();
    await tester.pump();
    expect(focusOf('um').hasPrimaryFocus, isTrue);
    there.value = false;
    await tester.pumpAndSettle();
    expect(focusOf('Como age').hasPrimaryFocus, isTrue);
  });

  testWidgets('its letters, twice as large, fit a phone', (tester) async {
    await showWidget(
      tester,
      const _Page(inside: Text('Uma explicação comprida o bastante para ir a mais de uma linha')),
      textScale: 2,
    );
    await tester.tap(find.text('Como age'));
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
  });
}
