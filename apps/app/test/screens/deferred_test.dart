import 'dart:io';

import 'package:app/routes/history_memory.dart';
import 'package:app/routes/route.dart';
import 'package:app/routes/router.dart';
import 'package:app/screens/deferred.dart';
import 'package:app/screens/table.dart';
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

  testWidgets('fetches the next part when another takes its place, and shows nothing of the one before', (
    tester,
  ) async {
    final ready = Part(() async {});
    var asked = 0;
    final next = Part(() async {
      if (++asked < 2) throw StateError('no connection');
    });
    await showWidget(tester, Deferred(ready, () => const Text('A primeira')));
    await tester.pump();
    expect(find.text('A primeira'), findsOneWidget);
    await showWidget(tester, Deferred(next, () => const Text('A segunda')));
    await tester.pump();
    expect((asked, find.text('A primeira').evaluate().length), (1, 0));
    await tester.pump(const Duration(seconds: 3));
    await tester.pump();
    expect((asked, find.text('A segunda').evaluate().length), (2, 1));
  });

  testWidgets('settings on a phone still has a back button before its late part arrives', (tester) async {
    final history = MemoryHistory('#/ajustes');
    final router = AppRouter(history);
    addTearDown(router.dispose);
    await showWidget(
      tester,
      RouterScope(
        router: router,
        child: settingsPage(part: Part(() => Future<void>.error(StateError('no connection')))),
      ),
    );
    await tester.pump();
    expect(find.bySemanticsLabel(t.conversation.back), findsOneWidget);
    await tester.tap(find.bySemanticsLabel(t.conversation.back));
    await tester.pumpAndSettle();
    expect(router.value, FixedRoute.home);
    await tester.pumpWidget(const SizedBox());
    await tester.pump(const Duration(seconds: 3));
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
        // Of a file for the web and one for the rest, the browser loads the first alone.
        final loaded = each[0]!.replaceFirst(RegExp(r"'[^']+'\s+if \(dart\.library\.js_interop\)"), '');
        for (final path in RegExp("'([^':]+)'").allMatches(loaded)) {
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
