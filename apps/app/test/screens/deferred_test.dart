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

  test('the first load reaches no screen that comes late', () {
    final late = RegExp("import '([^']+)' deferred as").allMatches(File('lib/screens/table.dart').readAsStringSync());
    final names = {for (final each in late) each[1]!.split('/').last};
    expect(names, contains('talk_screen.dart'));
    // From the start, by every import but the ones that come late.
    final reached = <Uri>{};
    void reach(Uri file, Uri from) {
      if (!reached.add(file)) return;
      expect(names, isNot(contains(file.pathSegments.last)), reason: '$from imports it');
      final imports = RegExp(r'^(?:import|export)\s[^;]*;', multiLine: true);
      for (final each in imports.allMatches(File.fromUri(file).readAsStringSync())) {
        if (each[0]!.contains(' deferred as ')) continue;
        for (final path in RegExp("'([^':]+)'").allMatches(each[0]!)) {
          reach(file.resolve(path[1]!), file);
        }
      }
    }

    final start = File('lib/main.dart').absolute.uri;
    reach(start, start);
    expect(
      reached.map((file) => file.pathSegments.last),
      containsAll(['table.dart', 'home_list.dart', 'device_web.dart']),
    );
  });
}
