import 'package:app/screens/talk/words_field.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../../app_kit.dart';

/// The field of the note, which takes ten letters here.
const _max = 10;

void main() {
  setUpAll(loadFonts);

  group('a text with a limit, when more comes than there is room for,', () {
    late String text;

    /// What the field holds after [now] comes in the place of [was], as a paste or a keyboard says it.
    Future<String> after(WidgetTester tester, String was, TextEditingValue now) async {
      text = was;
      final focus = FocusNode();
      addTearDown(focus.dispose);
      await tester.pumpWidget(const SizedBox());
      await showWidget(
        tester,
        StatefulBuilder(
          builder: (context, setState) => WordsField(
            text: text,
            label: 'Recado',
            focusNode: focus,
            max: _max,
            onChanged: (next) => setState(() => text = next),
          ),
        ),
      );
      await tester.showKeyboard(find.byType(EditableText));
      tester.testTextInput.updateEditingValue(now);
      await tester.pump();
      expect(tester.widget<EditableText>(find.byType(EditableText)).controller.text, text);
      return text;
    }

    TextEditingValue at(String text, int caret, {TextRange composing = TextRange.empty}) => TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: caret),
      composing: composing,
    );
    int caret(WidgetTester tester) =>
        tester.widget<EditableText>(find.byType(EditableText)).controller.selection.extentOffset;

    testWidgets('keeps all that was there, wherever it is pasted', (tester) async {
      expect(await after(tester, 'abcdefgh', at('12345abcdefgh', 5)), '12abcdefgh');
      expect(caret(tester), 2);
      expect(await after(tester, 'abcdefgh', at('abcd12345efgh', 9)), 'abcd12efgh');
      expect(caret(tester), 6);
      expect(await after(tester, 'abcdefgh', at('abcdefgh12345', 13)), 'abcdefgh12');
    });

    testWidgets('cuts what takes the place of a selection, and nothing beside it', (tester) async {
      expect(await after(tester, 'abcdefghij', at('ab1234567ghij', 9)), 'ab1234ghij');
      expect(caret(tester), 6);
    });

    testWidgets('takes no letter more once it is full, at its start and at its end', (tester) async {
      expect(await after(tester, 'abcdefghij', at('Xabcdefghij', 1)), 'abcdefghij');
      expect(await after(tester, 'abcdefghij', at('abcdeXfghij', 6)), 'abcdefghij');
      expect(await after(tester, 'abcdefghij', at('abcdefghijX', 11)), 'abcdefghij');
    });

    testWidgets('keeps what is beside a word that an input method still writes', (tester) async {
      const word = TextRange(start: 2, end: 6);
      expect(await after(tester, 'abcdefghi', at('abWXYZcdefghi', 6, composing: word)), 'abWcdefghi');
    });

    testWidgets('cuts no letter in two', (tester) async {
      expect(await after(tester, 'abcdefghi', at('🌵abcdefghi', 2)), 'abcdefghi');
      expect(await after(tester, 'ab😀cdefgh', at('ab😁😀cdefgh', 4)), 'ab😀cdefgh');
      expect(await after(tester, 'abcdefg😀', at('abcdefg😀😁', 11)), 'abcdefg😀');
    });

    testWidgets('lets what is there be taken away', (tester) async {
      expect(await after(tester, 'abcdefghij', at('abcdefgij', 7)), 'abcdefgij');
    });
  });

  testWidgets('labels the phone keyboard action as send when Enter submits', (tester) async {
    final focus = FocusNode();
    addTearDown(focus.dispose);
    await showWidget(
      tester,
      WordsField(text: '', label: 'Recado', focusNode: focus, onChanged: (_) {}, onSubmit: () {}),
    );
    final editable = tester.widget<EditableText>(find.byType(EditableText));
    expect(editable.textInputAction, TextInputAction.send);
    expect(editable.onEditingComplete, isNotNull);
  }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));
}
