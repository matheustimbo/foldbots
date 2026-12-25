import 'dart:ui';

import 'package:app/screens/home/search_field.dart';
import 'package:app/ui/line_field.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../app_kit.dart';
import '../screens/talk/talk_kit.dart' hide loadFonts;

/// On the web a screen reader writes in an element of the page, and Flutter's engine disables it unless the
/// field says that it is enabled. `EditableText` alone says nothing.
void main() {
  setUpAll(loadFonts);

  void isEnabled(WidgetTester tester, int count) {
    final fields = find.semantics.byPredicate((node) => node.flagsCollection.isTextField).evaluate().toList();
    expect(fields, hasLength(count));
    for (final field in fields) {
      expect(field.flagsCollection.isEnabled, Tristate.isTrue, reason: '"${field.label}"');
    }
  }

  testWidgets('a line takes the words of a screen reader', (tester) async {
    await showWidget(tester, LineField(label: 'Nome', value: '', onChanged: (_) {}, onEnter: () {}));
    isEnabled(tester, 1);
  });

  testWidgets('so do the search and the field of a message', (tester) async {
    await openTalk(tester, bento(), size: phone);
    isEnabled(tester, 1);
    await showWidget(
      tester,
      SearchField(label: t.home.search, hint: t.home.openSearch, text: TextEditingController(), focusNode: FocusNode()),
    );
    isEnabled(tester, 1);
  });
}
