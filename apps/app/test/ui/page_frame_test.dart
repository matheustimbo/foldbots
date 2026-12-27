import 'package:app/theme/theme.dart';
import 'package:app/ui/line_field.dart';
import 'package:app/ui/page_buttons.dart';
import 'package:app/ui/page_frame.dart';
import 'package:app/ui/press.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart';

void main() {
  setUpAll(loadFonts);

  final client = FakeClient(space([bot('Nina')]).copyWith(status: ConnectionStatus.live));

  Widget page({FocusNode? scrollFocus, Widget? foot, Widget? child, String? under}) => PageFrame(
    title: 'Novo bot',
    under: under,
    back: 'Voltar',
    onBack: () {},
    scrollFocus: scrollFocus,
    foot: foot,
    child: child ?? const SizedBox(key: ValueKey('child'), height: 2000),
  );

  Rect at(WidgetTester tester, String key) => tester.getRect(find.byKey(ValueKey(key)));

  testWidgets('the header floats over what scrolls, with the title in its middle', (tester) async {
    await showWidget(tester, page(), client: client);
    expect(tester.getCenter(find.text('Novo bot')).dx, moreOrLessEquals(phone.width / 2, epsilon: 0.6));
    expect(tester.getRect(find.byType(BackArrow)), const Rect.fromLTWH(14, 12, 44, 44));
    expect(at(tester, 'child').top, Sizes.formStart);
    expect(at(tester, 'child').left, Sizes.formSide);
    await tester.drag(find.byType(Scrollable), const Offset(0, -500));
    await tester.pump();
    expect(at(tester, 'child').top, lessThan(0));
    expect(find.text('Novo bot').hitTestable(), findsOneWidget);
  });

  testWidgets('what it has is in one column, in its middle, with less room at its sides in a small window', (
    tester,
  ) async {
    await showWidget(tester, page(), size: const Size(1000, 800), client: client);
    expect(at(tester, 'child').width, Sizes.form);
    expect(at(tester, 'child').center.dx, moreOrLessEquals(500, epsilon: 1));
    expect(at(tester, 'child').top, Sizes.formStartWide);
    resize(tester, const Size(320, 700));
    await tester.pump();
    expect((at(tester, 'child').left, at(tester, 'child').right), (14, 306));
    resize(tester, const Size(390, 600));
    await tester.pump();
    expect(at(tester, 'child').top, 65);
  });

  testWidgets('the title grows with the letters, and what it has starts under it', (tester) async {
    await showWidget(tester, page(under: 'Fazendo o bot'), client: client, textScale: 3);
    expect(tester.takeException(), isNull);
    expect(at(tester, 'child').top, greaterThan(tester.getRect(find.text('Fazendo o bot')).bottom));
  });

  testWidgets('the button floats over the foot, and the end of the page comes out from under it', (tester) async {
    await showWidget(
      tester,
      page(foot: MainButton('Criar bot', onPress: () {})),
      client: client,
    );
    final button = tester.getRect(find.byType(MainButton));
    expect(button.height, Sizes.action);
    expect(button.width, greaterThanOrEqualTo(Sizes.actionWidth));
    expect(button.width, lessThan(300));
    expect(button.center.dx, phone.width / 2);
    expect(button.bottom, phone.height - 16);
    final position = tester.state<ScrollableState>(find.byType(Scrollable)).position;
    position.jumpTo(position.maxScrollExtent);
    await tester.pump();
    expect(at(tester, 'child').bottom, lessThan(button.top));
  });

  testWidgets('what gets the focus comes out from under the header and the button', (tester) async {
    final nodes = [for (var i = 0; i < 30; i++) FocusNode()];
    addTearDown(() {
      for (final node in nodes) {
        node.dispose();
      }
    });
    await showWidget(
      tester,
      page(
        foot: MainButton('Criar bot', onPress: () {}),
        child: Column(
          children: [
            for (final (i, node) in nodes.indexed)
              Press(
                onPress: () {},
                focusNode: node,
                child: SizedBox(height: 60, child: Text('$i')),
              ),
          ],
        ),
      ),
      client: client,
    );
    final header = tester.getRect(find.byType(BackArrow)).bottom;
    final button = tester.getRect(find.byType(MainButton)).top;
    void seen(int i) {
      final row = tester.getRect(find.text('$i'));
      expect(row.top, greaterThanOrEqualTo(header), reason: 'row $i');
      expect(row.bottom, lessThanOrEqualTo(button), reason: 'row $i');
    }

    nodes.first.requestFocus();
    await tester.pump();
    for (var i = 1; i < 20; i++) {
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pumpAndSettle();
      expect(nodes[i].hasPrimaryFocus, isTrue);
      seen(i);
    }
    for (var i = 18; i >= 0; i--) {
      await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
      await tester.pumpAndSettle();
      seen(i);
    }
  });

  testWidgets('a field that is written in comes out from under the button', (tester) async {
    await showWidget(
      tester,
      page(
        foot: MainButton('Criar bot', onPress: () {}),
        child: const Column(children: [SizedBox(height: 700), _Written(), SizedBox(height: 700)]),
      ),
      client: client,
    );
    tester.widget<EditableText>(find.byType(EditableText)).focusNode.requestFocus();
    await tester.pumpAndSettle();
    expect(
      tester.getRect(find.byType(EditableText)).bottom,
      lessThanOrEqualTo(tester.getRect(find.byType(MainButton)).top),
    );
  });

  testWidgets('what was written stays as the page gets a button, and loses it', (tester) async {
    final has = ValueNotifier(false);
    addTearDown(has.dispose);
    await showWidget(
      tester,
      ValueListenableBuilder(
        valueListenable: has,
        builder: (context, has, _) => page(
          foot: has ? MainButton('Salvar', onPress: () {}) : null,
          child: const _Written(),
        ),
      ),
      client: client,
    );
    await tester.enterText(find.byType(EditableText), 'Íris');
    for (final now in [true, false]) {
      has.value = now;
      await tester.pump();
      expect(find.text('Salvar'), now ? findsOneWidget : findsNothing);
      expect(find.text('Íris'), findsOneWidget, reason: 'has: $now');
    }
  });

  testWidgets('ensureVisible brings a row out from under the floating header and footer', (tester) async {
    await showWidget(
      tester,
      page(
        foot: MainButton('Criar bot', onPress: () {}),
        child: Column(
          children: [
            for (var i = 0; i < 30; i++)
              Press(
                onPress: () {},
                child: SizedBox(height: 60, child: Text('row-$i')),
              ),
          ],
        ),
      ),
      client: client,
    );
    final header = tester.getRect(find.byType(BackArrow)).bottom;
    final button = tester.getRect(find.byType(MainButton)).top;
    await tester.ensureVisible(find.text('row-25'));
    await tester.pump();
    final low = tester.getRect(find.text('row-25'));
    expect(low.top, greaterThanOrEqualTo(header));
    expect(low.bottom, lessThanOrEqualTo(button));
    await tester.ensureVisible(find.text('row-2'));
    await tester.pump();
    final high = tester.getRect(find.text('row-2'));
    expect(high.top, greaterThanOrEqualTo(header));
    expect(high.bottom, lessThanOrEqualTo(button));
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
