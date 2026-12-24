import 'dart:io';

import 'package:app/screens/deferred.dart';
import 'package:app/words/words.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../app_kit.dart';

/// What the web fetches apart from the first load.
void main() {
  testWidgets('says that there is no connection, asks again, and then shows what came', (tester) async {
    var asked = 0;
    final part = Part(() async {
      if (++asked < 3) throw StateError('no connection');
    });
    await showWidget(tester, Deferred(part, () => const Text('A página')));
    await tester.pump();
    expect(find.text(t.app.reconnecting), findsOneWidget);
    await tester.pump(const Duration(seconds: 3));
    await tester.pump();
    expect((asked, find.text(t.app.reconnecting).evaluate().length), (2, 1));
    await tester.pump(const Duration(seconds: 3));
    await tester.pump();
    expect((asked, find.text('A página').evaluate().length), (3, 1));
  });

  testWidgets('is fetched once for all who ask, and is there in the first frame after that', (tester) async {
    var asked = 0;
    final part = Part(() async => asked++);
    Part.prefetch([part, part]);
    await tester.pump();
    await showWidget(tester, Deferred(part, () => const Text('A página')));
    expect((asked, find.text('A página').evaluate().length), (1, 1));
  });

  test('nothing but the table imports a screen that comes late', () {
    final late = RegExp("import '([^']+)' deferred as").allMatches(File('lib/screens/table.dart').readAsStringSync());
    final names = {for (final each in late) each[1]!.split('/').last};
    expect(names, contains('talk_screen.dart'));
    for (final file in Directory('lib').listSync(recursive: true).whereType<File>()) {
      if (file.path.endsWith('screens/table.dart')) continue;
      for (final each in RegExp("import '([^']+)'").allMatches(file.readAsStringSync())) {
        expect(names, isNot(contains(each[1]!.split('/').last)), reason: file.path);
      }
    }
  });
}
