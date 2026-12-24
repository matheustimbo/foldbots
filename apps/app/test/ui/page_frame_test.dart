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

  Widget page({bool stays = false, FocusNode? scrollFocus, Widget? aside, Widget? child}) => PageFrame(
    title: 'Novo bot',
    back: 'Voltar',
    onBack: () {},
    aside: aside,
    scrollFocus: scrollFocus,
    top: const SizedBox(key: ValueKey('top'), height: 120, child: Text('o bot')),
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
    final written = _Written();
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
}

class _Written extends StatefulWidget {
  @override
  State<_Written> createState() => _WrittenState();
}

class _WrittenState extends State<_Written> {
  String value = '';

  @override
  Widget build(BuildContext context) =>
      LineField(label: 'Nome', value: value, onChanged: (now) => setState(() => value = now), onEnter: () {});
}
