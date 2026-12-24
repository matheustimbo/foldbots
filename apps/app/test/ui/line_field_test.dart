import 'package:app/theme/theme.dart';
import 'package:app/ui/line_field.dart';
import 'package:app/words/words.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../app_kit.dart';

/// A page that keeps what is written, as a page does.
class _Page extends StatefulWidget {
  const _Page(this.build);
  final Widget Function(String value, ValueChanged<String> onChanged) build;

  @override
  State<_Page> createState() => _PageState();
}

class _PageState extends State<_Page> {
  String value = '';

  @override
  Widget build(BuildContext context) => widget.build(value, (now) => setState(() => value = now));
}

void main() {
  setUpAll(loadFonts);

  testWidgets('a field cuts what does not fit, letter by letter, and counts from near the end on', (tester) async {
    await showWidget(
      tester,
      _Page(
        (value, onChanged) =>
            LineField(label: 'Nome', value: value, max: 5, near: 4, onChanged: onChanged, onEnter: () {}),
      ),
    );
    await tester.enterText(find.byType(EditableText), 'abc');
    await tester.pump();
    expect(find.text(t.newBot.counted(3, 5)), findsNothing);
    // Each of these is one letter, of two units.
    await tester.enterText(find.byType(EditableText), '🌵🌵🌵🌵🌵🌵🌵');
    await tester.pump();
    expect(find.text('🌵🌵🌵🌵🌵'), findsOneWidget);
    expect(find.text(t.newBot.counted(5, 5)), findsOneWidget);
  });

  testWidgets('a full field refuses what is written into it, and keeps what was there', (tester) async {
    await showWidget(
      tester,
      _Page((value, onChanged) => LineField(label: 'Nome', value: value, max: 5, onChanged: onChanged, onEnter: () {})),
    );
    await tester.enterText(find.byType(EditableText), 'aabcd');
    await tester.pump();
    Future<TextEditingValue> write(String text, int cursor) async {
      tester.testTextInput.updateEditingValue(
        TextEditingValue(
          text: text,
          selection: TextSelection.collapsed(offset: cursor),
        ),
      );
      await tester.pump();
      return tester.widget<EditableText>(find.byType(EditableText)).controller.value;
    }

    expect(
      await write('xaabcd', 1),
      const TextEditingValue(text: 'aabcd', selection: TextSelection.collapsed(offset: 0)),
    );
    // The same letter as its neighbour.
    expect(
      await write('aaabcd', 1),
      const TextEditingValue(text: 'aabcd', selection: TextSelection.collapsed(offset: 0)),
    );
    // Over "bc" there is room for two of what is pasted.
    expect(
      await write('aaxyzd', 5),
      const TextEditingValue(text: 'aaxyd', selection: TextSelection.collapsed(offset: 4)),
    );
    // What is taken away goes.
    expect(await write('aad', 2), const TextEditingValue(text: 'aad', selection: TextSelection.collapsed(offset: 2)));
  });

  testWidgets('a screen reader hears the hint of a field', (tester) async {
    final semantics = tester.ensureSemantics();
    await showWidget(
      tester,
      LineField(
        aloud: 'Função',
        hint: 'Uma palavra',
        placeholder: 'jardim',
        value: '',
        onChanged: (_) {},
        onEnter: () {},
      ),
    );
    expect(tester.getSemantics(find.byType(EditableText)).hint, 'Uma palavra');
    semantics.dispose();
  });

  testWidgets('a screen reader hears its name, what is wrong, and what is written', (tester) async {
    final semantics = tester.ensureSemantics();
    await showWidget(
      tester,
      LineField(label: 'Nome', value: 'Íris', wrong: 'Já existe', onChanged: (_) {}, onEnter: () {}),
    );
    final node = tester.getSemantics(find.byType(EditableText)).getSemanticsData();
    expect(node.label, 'Nome');
    expect(node.value, 'Íris');
    expect(node.hint, 'Já existe');
    expect(node.validationResult, SemanticsValidationResult.invalid);
    expect(node.flagsCollection.isTextField, isTrue);
    expect(find.bySemanticsLabel('Já existe'), findsOneWidget);
    semantics.dispose();
  });

  testWidgets('a field with no name over it still says one, and its hint', (tester) async {
    final semantics = tester.ensureSemantics();
    await showWidget(
      tester,
      LineField(aloud: 'Função', hint: 'Uma palavra', value: '', onChanged: (_) {}, onEnter: () {}),
    );
    expect(tester.getSemantics(find.byType(EditableText)).label, 'Função');
    expect(find.text('Uma palavra'), findsOneWidget);
    semantics.dispose();
  });

  testWidgets('Enter is the page\'s, and the focus stays', (tester) async {
    var entered = 0;
    final focus = FocusNode();
    addTearDown(focus.dispose);
    await showWidget(
      tester,
      LineField(label: 'Nome', value: 'a', focusNode: focus, onChanged: (_) {}, onEnter: () => entered++),
    );
    await tester.tap(find.text('Nome'));
    await tester.pump();
    expect(focus.hasFocus, isTrue);
    await tester.testTextInput.receiveAction(TextInputAction.next);
    await tester.pump();
    expect(entered, 1);
    expect(focus.hasFocus, isTrue);
  });

  testWidgets('an Enter that chooses a word of an input method is not one', (tester) async {
    var entered = 0;
    await showWidget(tester, LineField(label: 'Nome', value: '', onChanged: (_) {}, onEnter: () => entered++));
    await tester.showKeyboard(find.byType(EditableText));
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: 'か',
        selection: TextSelection.collapsed(offset: 1),
        composing: TextRange(start: 0, end: 1),
      ),
    );
    await tester.testTextInput.receiveAction(TextInputAction.next);
    expect(entered, 0);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('what the page writes is shown, and a fixed field takes nothing', (tester) async {
    Widget field(String value) =>
        LineField(label: 'Nome', value: value, fixed: true, onChanged: (_) => fail('it is fixed'), onEnter: () {});
    await showWidget(tester, field('Íris'));
    await showWidget(tester, field('Nina'));
    expect(find.text('Nina'), findsOneWidget);
    expect(tester.widget<EditableText>(find.byType(EditableText)).readOnly, isTrue);
  });

  testWidgets('a name after its mark starts small, and is the last field', (tester) async {
    await showWidget(
      tester,
      LineField(label: 'Nome', prefix: '#', placeholder: 'geral', value: '', onChanged: (_) {}, onEnter: () {}),
    );
    final input = tester.widget<EditableText>(find.byType(EditableText));
    expect(input.textCapitalization, TextCapitalization.none);
    expect(input.textInputAction, TextInputAction.done);
    expect(visible(tester, 'geral'), isTrue);
    await tester.enterText(find.byType(EditableText), 'a');
    await tester.pump();
    expect(visible(tester, 'geral'), isFalse);
  });

  testWidgets('its letters, twice as large, are not cut', (tester) async {
    await showWidget(
      tester,
      LineField(
        label: 'Como este aparelho se chama na sua lista',
        value: 'Um nome bem comprido para um aparelho da casa',
        max: 50,
        near: 30,
        wrong: 'Este nome já é de outro aparelho deste espaço',
        onChanged: (_) {},
        onEnter: () {},
      ),
      textScale: 2,
    );
    expect(tester.takeException(), isNull);
    final line = tester.getSize(find.byType(EditableText)).height;
    expect(line, greaterThanOrEqualTo(2 * TextStyles.body.fontSize! * TextStyles.body.height!));
  });

  testWidgets('the focus builds again only the line around it', (tester) async {
    final focus = FocusNode();
    addTearDown(focus.dispose);
    await showWidget(tester, LineField(label: 'Nome', value: '', focusNode: focus, onChanged: (_) {}, onEnter: () {}));
    final rebuilt = await rebuiltBy(tester, focus.requestFocus);
    expect(rebuilt.map((element) => element.widget.runtimeType), isNot(contains(LineField)));
  });

  testWidgets('what the page wrote of a field is said with it, until something is wrong', (tester) async {
    final semantics = tester.ensureSemantics();
    final focus = FocusNode();
    addTearDown(focus.dispose);
    final wrongs = ValueNotifier<String?>(null);
    addTearDown(wrongs.dispose);
    await showWidget(
      tester,
      ValueListenableBuilder(
        valueListenable: wrongs,
        builder: (context, wrong, _) => LineField(
          aloud: 'Nome',
          described: 'Como ele aparece',
          wrong: wrong,
          focusNode: focus,
          value: '',
          onChanged: (_) {},
          onEnter: () {},
        ),
      ),
    );
    Future<String> hint(String? wrong) async {
      wrongs.value = wrong;
      focus.requestFocus();
      await tester.pump();
      return tester.getSemantics(find.byType(EditableText)).hint;
    }

    expect(await hint(null), 'Como ele aparece');
    expect(find.text('Como ele aparece'), findsNothing);
    final field = tester.state(find.byType(EditableText));
    expect(await hint('Falta o nome'), 'Falta o nome');
    expect(await hint(null), 'Como ele aparece');
    expect(tester.state(find.byType(EditableText)), same(field));
    semantics.dispose();
  });

  testWidgets('a path is not corrected, and other words are', (tester) async {
    for (final corrects in [true, false]) {
      await showWidget(
        tester,
        LineField(aloud: 'Pasta', corrects: corrects, value: '', onChanged: (_) {}, onEnter: () {}),
      );
      final input = tester.widget<EditableText>(find.byType(EditableText));
      expect(input.autocorrect, corrects);
      expect(input.enableSuggestions, corrects);
    }
  });
}
