import 'package:app/theme/theme.dart';
import 'package:app/ui/line_field.dart';
import 'package:app/ui/page_buttons.dart';
import 'package:app/ui/page_frame.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart';

void main() {
  setUpAll(loadFonts);

  final client = FakeClient(space([bot('Nina')]).copyWith(status: ConnectionStatus.live));

  Widget page({double topHeight = 120, bool stays = false, FocusNode? scrollFocus, Widget? aside, Widget? child}) =>
      PageFrame(
        title: 'Novo bot',
        back: 'Voltar',
        onBack: () {},
        aside: aside,
        scrollFocus: scrollFocus,
        top: SizedBox(key: const ValueKey('top'), height: topHeight, child: const Text('o bot')),
        topStays: stays,
        child: child ?? const SizedBox(key: ValueKey('child'), height: 2000),
      );

  Rect at(WidgetTester tester, String key) => tester.getRect(find.byKey(ValueKey(key)));

  testWidgets('with 800 of width the page has two columns, and what it is about stays in sight', (tester) async {
    await showWidget(tester, page(), size: const Size(1000, 700), client: client);
    expect(at(tester, 'top').width, 290);
    expect(at(tester, 'child').width, 560);
    expect(at(tester, 'child').left - at(tester, 'top').right, 24);
    // In the middle of the page, after its border.
    expect(at(tester, 'top').left - 1, moreOrLessEquals(1000 - at(tester, 'child').right, epsilon: 1.1));
    final header = tester.getRect(find.text('Novo bot')).bottom;
    await tester.drag(find.byType(CustomScrollView), const Offset(0, -500));
    await tester.pump();
    expect(at(tester, 'child').top, lessThan(0));
    expect(at(tester, 'top').top, inInclusiveRange(header, Sizes.talkTopWide + 1));
  });

  testWidgets('with less it is over the rest, and stays only when the page says so', (tester) async {
    for (final stays in [false, true]) {
      await showWidget(tester, page(stays: stays), client: client);
      await tester.pump();
      expect(at(tester, 'child').top, greaterThanOrEqualTo(at(tester, 'top').bottom));
      await tester.drag(find.byType(CustomScrollView), const Offset(0, -500));
      await tester.pump();
      expect(find.text('o bot').hitTestable(), stays ? findsOneWidget : findsNothing, reason: 'stays: $stays');
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets('what was written stays as the page goes from one column to two', (tester) async {
    const written = _Written();
    await showWidget(tester, page(child: written), client: client);
    await tester.enterText(find.byType(EditableText), 'Íris');
    resize(tester, const Size(1000, 700));
    await tester.pump();
    expect(at(tester, 'top').width, 290);
    expect(find.text('Íris'), findsOneWidget);
  });

  testWidgets('what is in it knows whether there are two columns', (tester) async {
    Widget child() => Builder(builder: (context) => Text('${PageFrame.hasTwoColumns(context)}'));
    await showWidget(tester, page(child: child()), client: client);
    expect(find.text('false'), findsOneWidget);
    resize(tester, const Size(1000, 700));
    await tester.pump();
    expect(find.text('true'), findsOneWidget);
  });

  testWidgets('what scrolls takes the focus, and then the keyboard scrolls it', (tester) async {
    final focus = FocusNode();
    addTearDown(focus.dispose);
    await showWidget(tester, page(scrollFocus: focus), client: client);
    focus.requestFocus();
    await tester.pump();
    expect(focus.hasPrimaryFocus, isTrue);
    final before = at(tester, 'child').top;
    await tester.sendKeyEvent(LogicalKeyboardKey.pageDown);
    await tester.pumpAndSettle();
    expect(at(tester, 'child').top, lessThan(before));
  });

  testWidgets('a button in the header leaves room for the title, at 200% too', (tester) async {
    await showWidget(
      tester,
      page(aside: MainButton('Salvar o que mudou', inHeader: true, onPress: () {})),
      client: client,
      textScale: 2,
    );
    expect(tester.takeException(), isNull);
    expect(tester.getSize(find.byType(MainButton)).width, lessThanOrEqualTo(phone.width * 0.6));
  });

  testWidgets('beside the rest, the end of what is taller than the page comes into view', (tester) async {
    for (final rest in [100.0, 2000.0]) {
      final child = SizedBox(key: const ValueKey('child'), height: rest);
      await showWidget(
        tester,
        page(topHeight: 600, child: child),
        size: const Size(900, 390),
        client: client,
      );
      await tester.pump();
      tester.state<ScrollableState>(find.byType(Scrollable)).position.jumpTo(100);
      await tester.pump();
      final pinned = at(tester, 'top').top;
      final position = tester.state<ScrollableState>(find.byType(Scrollable)).position;
      position.jumpTo(position.maxScrollExtent);
      await tester.pump();
      expect(at(tester, 'top').bottom, lessThanOrEqualTo(390), reason: 'beside $rest');
      expect(at(tester, 'top').top, lessThan(pinned));
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets('what was written stays as the page gets what it is about, and loses it', (tester) async {
    final top = ValueNotifier(false);
    addTearDown(top.dispose);
    await showWidget(
      tester,
      ValueListenableBuilder(
        valueListenable: top,
        builder: (context, has, _) => PageFrame(
          title: 'Novo bot',
          back: 'Voltar',
          onBack: () {},
          top: has ? const Text('o bot') : null,
          child: const _Written(),
        ),
      ),
      client: client,
    );
    await tester.enterText(find.byType(EditableText), 'Íris');
    for (final has in [true, false]) {
      top.value = has;
      await tester.pump();
      expect(find.text('o bot'), has ? findsOneWidget : findsNothing);
      expect(find.text('Íris'), findsOneWidget, reason: 'has: $has');
    }
  });
}

class _Written extends StatefulWidget {
  const _Written();

  @override
  State<_Written> createState() => _WrittenState();
}

class _WrittenState extends State<_Written> {
  String value = '';

  @override
  Widget build(BuildContext context) =>
      LineField(label: 'Nome', value: value, onChanged: (now) => setState(() => value = now), onEnter: () {});
}
